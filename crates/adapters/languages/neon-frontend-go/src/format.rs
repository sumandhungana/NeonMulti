//! Creates the functions that write values of a type as text, for `fmt`.
//!
//! The library has a function for each kind of value; see `library/fmt.go`. What is created here
//! takes values apart and calls them.

use neon_abi::runtime;
use neon_hir as hir;
use neon_hir::ExpressionKind;
use neon_nir::{Constant, IntPredicate, Type};

use crate::check::{Checker, Result, constant};
use crate::error::Position;
use crate::helpers::Helper;
use crate::lists::{add, compare, int, local, make, null, statement};
use crate::places::Located;
use crate::selection::{Found, Selection};
use crate::types::GoType;
use crate::values::cast;

/// The printer and the depth of the current value.
struct Context {
    printer: hir::Expression,
    depth: hir::Expression,
}

impl Checker<'_> {
    /// Whether `fmt.Println` shows a value of a type without calling anything.
    pub(crate) fn is_plain(&self, ty: GoType) -> bool {
        let is_basic = ty.is_scalar() || ty.basic() == GoType::String;
        is_basic && self.print_method(ty).is_none()
    }

    /// The method that `fmt` calls to write a value.
    fn print_method(&self, ty: GoType) -> Option<Selection> {
        let error = self.text_method(ty, "Error");
        error.or_else(|| self.text_method(ty, "String"))
    }

    fn printer_type(&mut self) -> Result<Type> {
        let ty = self.library_type("printer")?;
        Ok(self.types.pointer_type(ty))
    }

    /// Calls a function of the library with the printer as the first argument.
    fn write_call(
        &mut self,
        name: &str,
        context: &Context,
        arguments: Vec<hir::Expression>,
    ) -> Result<hir::Expression> {
        let function = self.library_function(name)?;
        let mut all = vec![context.printer.clone()];
        all.extend(arguments);
        Ok(self.invoke(Position::LIBRARY, function, all))
    }

    /// A number for an object, like an address.
    pub(crate) fn address_number(&mut self, object: hir::Expression) -> hir::Expression {
        let root = Type::Ref(self.types.root());
        let object = make(root, ExpressionKind::Cast(Box::new(object)));
        let call = ExpressionKind::RuntimeCall(&runtime::GO_ADDRESS, vec![object]);
        make(Type::I64, call)
    }

    /// Creates the call that writes a value within another one.
    fn write_inner(
        &mut self,
        ty: GoType,
        is_visible: bool,
        context: &Context,
        parts: Vec<hir::Expression>,
    ) -> hir::Statement {
        let format = self.helper(Helper::Format(ty, is_visible));
        let depth = add(context.depth.clone(), int(1));
        let mut arguments = vec![context.printer.clone(), depth];
        arguments.extend(parts);
        statement(ExpressionKind::Call(format, arguments))
    }

    /// The code that writes a value of a type. Methods for text are only used if there is no way
    /// to it through a field with a private name.
    pub(crate) fn format_code(
        &mut self,
        ty: GoType,
        is_visible: bool,
    ) -> Result<(usize, Vec<hir::Statement>)> {
        let printer = self.printer_type()?;
        let printer = local(self.temporary(printer), printer);
        let depth = local(self.temporary(Type::I64), Type::I64);
        let context = Context { printer, depth };
        let first = self.locals("value", ty);
        let count = self.frame.locals.len();
        let parts = self.local_parts(first, ty);
        let mut output = Vec::new();
        if let Some(method) = self.print_method(ty).filter(|_| is_visible) {
            self.write_method(ty, &method, &context, &parts, &mut output)?;
        }
        let name = self.types.full_name(ty);
        let call = match self.types.underlying(ty) {
            GoType::Slice(_) | GoType::Array(_) => {
                self.write_list(ty, is_visible, &context, &parts, &mut output)?;
                return Ok((count, output));
            }
            GoType::Map(_) => {
                self.write_map(ty, is_visible, &context, &parts, &mut output)?;
                return Ok((count, output));
            }
            GoType::Structure(_) => {
                self.write_structure(ty, is_visible, &context, &parts, &mut output)?;
                return Ok((count, output));
            }
            GoType::Interface(_) => {
                let nil = compare(
                    IntPredicate::Eq,
                    parts[0].clone(),
                    null(parts[0].ty.unwrap_or(Type::Ptr)),
                );
                let text = self.text(&name);
                let write_nil = self.write_call("formatNilInterface", &context, text)?;
                let any = self.helper(Helper::FormatAny(is_visible));
                let depth = add(context.depth.clone(), int(1));
                let arguments = vec![context.printer.clone(), depth, parts[0].clone()];
                output.push(hir::Statement::If {
                    condition: nil,
                    then_body: vec![hir::Statement::Expression(write_nil)],
                    else_body: vec![statement(ExpressionKind::Call(any, arguments))],
                });
                return Ok((count, output));
            }
            GoType::String => self.write_call("formatText", &context, parts.clone())?,
            GoType::Bool => self.write_call("formatBool", &context, parts.clone())?,
            GoType::Pointer(_) | GoType::Function(_) | GoType::Channel(_) => {
                self.write_target(ty, is_visible, &context, &parts, &mut output)?;
                let mut arguments = vec![self.address_number(parts[0].clone())];
                arguments.extend(self.text(&name));
                self.write_call("formatPointer", &context, arguments)?
            }
            basic if basic.is_float() => {
                let bits = int(if basic == GoType::Float32 { 32 } else { 64 });
                let value = cast(parts[0].clone(), basic, GoType::Float64);
                self.write_call("formatFloat", &context, vec![value, bits])?
            }
            basic => {
                let is_signed = constant(Constant::Bool(!basic.is_unsigned()));
                let wide = if basic.is_unsigned() {
                    GoType::Uint64
                } else {
                    GoType::Int64
                };
                let value = cast(parts[0].clone(), basic, wide);
                self.write_call("formatInteger", &context, vec![value, is_signed])?
            }
        };
        // The verb may not suit the value.
        let text = self.text(&name);
        let begin = self.write_call("beginFailure", &context, text)?;
        let mut failure = Vec::new();
        let verb = self.keep(begin, &mut failure);
        let format = self.helper(Helper::Format(ty, is_visible));
        let mut arguments = vec![context.printer.clone(), int(0)];
        arguments.extend(parts);
        failure.push(statement(ExpressionKind::Call(format, arguments)));
        let end = self.write_call("endFailure", &context, vec![verb])?;
        failure.push(hir::Statement::Expression(end));
        output.push(hir::Statement::If {
            condition: call,
            then_body: Vec::new(),
            else_body: failure,
        });
        Ok((count, output))
    }

    fn write_method(
        &mut self,
        ty: GoType,
        method: &Selection,
        context: &Context,
        parts: &[hir::Expression],
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let mut body = Vec::new();
        let takes_nil = match method.found {
            Found::Method(index) => method.path.is_empty() && self.needs_pointer(index),
            _ => false,
        };
        if self.types.target(ty).is_some() && !takes_nil {
            let nil = null(parts[0].ty.unwrap_or(Type::Ptr));
            let write_nil = self.write_call("formatNil", context, Vec::new())?;
            body.push(hir::Statement::If {
                condition: compare(IntPredicate::Eq, parts[0].clone(), nil),
                then_body: vec![
                    hir::Statement::Expression(write_nil),
                    hir::Statement::Return(None),
                ],
                else_body: Vec::new(),
            });
        }
        let base = Located::Value(self.operand(ty, parts.to_vec()));
        let text = self.text_of(base, method, &mut body)?;
        let write = self.write_call("formatText", context, text)?;
        body.push(hir::Statement::Expression(write));
        body.push(hir::Statement::Return(None));
        output.push(hir::Statement::If {
            condition: self.write_call("usesMethods", context, Vec::new())?,
            then_body: body,
            else_body: Vec::new(),
        });
        Ok(())
    }

    /// Writes what a pointer refers to instead of an address, if that is a list or structure.
    fn write_target(
        &mut self,
        ty: GoType,
        is_visible: bool,
        context: &Context,
        parts: &[hir::Expression],
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let Some(target) = self.types.target(ty) else {
            return Ok(());
        };
        let is_list = self.types.entry(target).is_some()
            || self.types.element(target).is_some() && target.basic() != GoType::String;
        if !is_list && self.types.fields(target).is_none() {
            return Ok(());
        }
        let nil = null(parts[0].ty.unwrap_or(Type::Ptr));
        let is_known = compare(IntPredicate::Ne, parts[0].clone(), nil);
        let is_first = compare(IntPredicate::Eq, context.depth.clone(), int(0));
        let is_target = make(
            Type::Bool,
            ExpressionKind::And(Box::new(is_known), Box::new(is_first)),
        );
        let is_address = self.write_call("isPointerVerb", context, Vec::new())?;
        let mut body = Vec::new();
        let sign = self.text("&");
        let write = self.write_call("write", context, sign)?;
        body.push(hir::Statement::Expression(write));
        let pointer = self.operand(ty, parts.to_vec());
        let place = self.pointee(Position::LIBRARY, pointer, &mut body)?;
        let value = self.load(&place, &mut body);
        let value = self.parts_of(value);
        let value = self.settle(value, &mut body);
        body.push(self.write_inner(target, is_visible, context, value));
        body.push(hir::Statement::Return(None));
        output.push(hir::Statement::If {
            condition: is_target,
            then_body: vec![hir::Statement::If {
                condition: is_address,
                then_body: Vec::new(),
                else_body: body,
            }],
            else_body: Vec::new(),
        });
        Ok(())
    }

    fn write_list(
        &mut self,
        ty: GoType,
        is_visible: bool,
        context: &Context,
        parts: &[hir::Expression],
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let element = self.types.element(ty).unwrap_or(GoType::Uint8);
        let known = self.types.length(ty);
        let (start, length) = match known {
            Some(length) => (int(0), int(length)),
            None => (parts[1].clone(), parts[2].clone()),
        };
        let array = parts[0].clone();
        if self.types.underlying(element) == GoType::Uint8 {
            // Bytes can be text.
            let text = vec![array.clone(), start.clone(), length.clone()];
            let write = self.write_call("formatText", context, text)?;
            output.push(hir::Statement::If {
                condition: self.write_call("isBytesVerb", context, Vec::new())?,
                then_body: vec![
                    hir::Statement::Expression(write),
                    hir::Statement::Return(None),
                ],
                else_body: Vec::new(),
            });
        }
        let is_nil = match known {
            Some(_) => constant(Constant::Bool(false)),
            None => compare(
                IntPredicate::Eq,
                array.clone(),
                null(array.ty.unwrap_or(Type::Ptr)),
            ),
        };
        if known.is_none() {
            let mut arguments = vec![self.address_number(array.clone())];
            let name = self.types.full_name(ty);
            arguments.extend(self.text(&name));
            let write = self.write_call("formatPointer", context, arguments)?;
            output.push(hir::Statement::If {
                condition: self.write_call("isPointerVerb", context, Vec::new())?,
                then_body: vec![
                    hir::Statement::Expression(write),
                    hir::Statement::Return(None),
                ],
                else_body: Vec::new(),
            });
        }
        let name = self.types.full_name(ty);
        let mut arguments = self.text(&name);
        arguments.extend([is_nil, context.depth.clone()]);
        output.push(hir::Statement::If {
            condition: self.write_call("beginList", context, arguments)?,
            then_body: vec![hir::Statement::Return(None)],
            else_body: Vec::new(),
        });
        self.try_count_up(
            length,
            |checker, index, output| {
                let write = checker.write_call("separate", context, vec![index.clone()])?;
                output.push(hir::Statement::Expression(write));
                let parts = checker.element(array, add(start, index), element, output);
                let parts = checker.settle(parts, output);
                let write = checker.write_inner(element, is_visible, context, parts);
                output.push(write);
                Ok(())
            },
            output,
        )?;
        let end = self.write_call("endList", context, Vec::new())?;
        output.push(hir::Statement::Expression(end));
        Ok(())
    }

    fn write_map(
        &mut self,
        ty: GoType,
        is_visible: bool,
        context: &Context,
        parts: &[hir::Expression],
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let Some((key, value)) = self.types.entry(ty) else {
            return Ok(());
        };
        let name = self.types.full_name(ty);
        let nil = null(parts[0].ty.unwrap_or(Type::Ptr));
        let mut arguments = vec![self.address_number(parts[0].clone())];
        arguments.extend(self.text(&name));
        let write = self.write_call("formatPointer", context, arguments)?;
        output.push(hir::Statement::If {
            condition: self.write_call("isPointerVerb", context, Vec::new())?,
            then_body: vec![
                hir::Statement::Expression(write),
                hir::Statement::Return(None),
            ],
            else_body: Vec::new(),
        });
        let mut arguments = self.text(&name);
        arguments.push(compare(IntPredicate::Eq, parts[0].clone(), nil));
        output.push(hir::Statement::If {
            condition: self.write_call("beginMap", context, arguments)?,
            then_body: vec![hir::Statement::Return(None)],
            else_body: Vec::new(),
        });
        let position = Position::LIBRARY;
        let types = [key, value];
        let (function, call) = self.call_instance(position, "mapSorted", &types, parts.to_vec())?;
        let results = self.functions[function].results.clone();
        let results = self.results(position, &results, call).into_iter();
        let lists: Vec<_> = results.map(|list| self.detach(list, output)).collect();
        let length = lists[0][2].clone();
        self.try_count_up(
            length,
            |checker, index, output| {
                let write = checker.write_call("separate", context, vec![index.clone()])?;
                output.push(hir::Statement::Expression(write));
                for (position, (list, ty)) in lists.iter().zip(types).enumerate() {
                    if position == 1 {
                        let colon = checker.text(":");
                        let write = checker.write_call("write", context, colon)?;
                        output.push(hir::Statement::Expression(write));
                    }
                    let index = add(list[1].clone(), index.clone());
                    let parts = checker.element(list[0].clone(), index, ty, output);
                    let parts = checker.settle(parts, output);
                    let write = checker.write_inner(ty, is_visible, context, parts);
                    output.push(write);
                }
                Ok(())
            },
            output,
        )?;
        let end = self.write_call("endList", context, Vec::new())?;
        output.push(hir::Statement::Expression(end));
        Ok(())
    }

    fn write_structure(
        &mut self,
        ty: GoType,
        is_visible: bool,
        context: &Context,
        parts: &[hir::Expression],
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let name = self.types.full_name(ty);
        let name = self.text(&name);
        let begin = self.write_call("beginStructure", context, name)?;
        output.push(hir::Statement::Expression(begin));
        let fields = self.types.fields(ty).unwrap_or_default().to_vec();
        let mut next = 0;
        for (index, field) in fields.into_iter().enumerate() {
            let mut arguments = vec![int(index as i64)];
            arguments.extend(self.text(&field.name));
            let begin = self.write_call("beginField", context, arguments)?;
            output.push(hir::Statement::Expression(begin));
            let count = self.types.parts_count(field.ty);
            let value = parts[next..next + count].to_vec();
            next += count;
            // `fmt` cannot call methods of what private fields hold.
            let is_public = field.name.chars().next().is_some_and(char::is_uppercase);
            let write = self.write_inner(field.ty, is_visible && is_public, context, value);
            output.push(write);
        }
        let brace = self.text("}");
        let end = self.write_call("write", context, brace)?;
        output.push(hir::Statement::Expression(end));
        Ok(())
    }

    /// The code that writes what an interface holds.
    pub(crate) fn format_any(&mut self, is_visible: bool) -> Result<Vec<hir::Statement>> {
        let printer = self.printer_type()?;
        let printer = local(self.temporary(printer), printer);
        let depth = local(self.temporary(Type::I64), Type::I64);
        let any = Type::Ref(self.types.any_object());
        let object = local(self.temporary(any), any);
        let mut output = Vec::new();
        self.for_each_type(&object, &mut output, |checker, ty, _, body| {
            let value = checker.held_value(&object, ty, body);
            let mut arguments = vec![printer.clone(), depth.clone()];
            arguments.extend(checker.parts_of(value));
            let format = checker.helper(Helper::Format(ty, is_visible));
            body.push(statement(ExpressionKind::Call(format, arguments)));
            body.push(hir::Statement::Return(None));
            true
        });
        Ok(output)
    }

    /// The code that writes the value of a panic. Basic types get their name if they have one.
    pub(crate) fn format_panic(&mut self) -> Result<Vec<hir::Statement>> {
        let printer = self.printer_type()?;
        let printer = local(self.temporary(printer), printer);
        let context = Context {
            printer: printer.clone(),
            depth: int(0),
        };
        let any = Type::Ref(self.types.any_object());
        let object = local(self.temporary(any), any);
        let mut output = Vec::new();
        let mut result = Ok(());
        self.for_each_type(&object, &mut output, |checker, ty, _, body| {
            let mut write = |checker: &mut Self| -> Result<()> {
                let value = checker.held_value(&object, ty, body);
                let basic = checker.types.underlying(ty);
                let is_basic = basic.is_scalar() || basic == GoType::String;
                let name = checker.types.full_name(ty);
                let text = |checker: &mut Self, text: &str, body: &mut Vec<_>| -> Result<()> {
                    let text = checker.text(text);
                    let write = checker.write_call("write", &context, text)?;
                    body.push(hir::Statement::Expression(write));
                    Ok(())
                };
                let parts = checker.parts_of(value);
                if !is_basic {
                    text(checker, &format!("({name}) "), body)?;
                    let address = vec![checker.address_number(object.clone())];
                    let write = checker.write_call("formatAddress", &context, address)?;
                    body.push(hir::Statement::Expression(write));
                    return Ok(());
                }
                let quote = if basic == GoType::String { "\"" } else { "" };
                if ty.defined_index().is_some() {
                    text(checker, &format!("{name}({quote}"), body)?;
                }
                let format = checker.helper(Helper::Format(basic, true));
                let mut arguments = vec![printer.clone(), int(0)];
                arguments.extend(parts);
                body.push(statement(ExpressionKind::Call(format, arguments)));
                if ty.defined_index().is_some() {
                    text(checker, &format!("{quote})"), body)?;
                }
                Ok(())
            };
            if let Err(error) = write(checker) {
                result = Err(error);
            }
            body.push(hir::Statement::Return(None));
            true
        });
        result.map(|()| output)
    }

    /// The code that writes a floating-point number, given the verb, precision and size.
    pub(crate) fn format_number(&mut self) -> Vec<hir::Statement> {
        let [number, verb, precision, bits] =
            [Type::F64, Type::I32, Type::I64, Type::I64].map(|ty| local(self.temporary(ty), ty));
        let mut output = Vec::new();
        // No number has more digits than this in front of the point.
        let room = add(precision.clone(), int(400));
        let bytes = self.types.array_of(GoType::Uint8);
        let array = make(
            Type::Ref(bytes),
            ExpressionKind::NewArray(bytes, Box::new(room)),
        );
        let array = self.keep(array, &mut output);
        let arguments = vec![number, verb, precision, bits, array.clone()];
        let length = ExpressionKind::RuntimeCall(&runtime::GO_FORMAT_FLOAT, arguments);
        let length = self.keep(make(Type::I64, length), &mut output);
        self.return_parts(vec![array, int(0), length], &mut output);
        output
    }

    pub(crate) fn is_printable(&mut self) -> Vec<hir::Statement> {
        let character = local(self.temporary(Type::I32), Type::I32);
        let kind = ExpressionKind::RuntimeCall(&runtime::GO_IS_PRINTABLE, vec![character]);
        let answer = compare(
            IntPredicate::Ne,
            make(Type::I32, kind),
            constant(Constant::I32(0)),
        );
        vec![hir::Statement::Return(Some(answer))]
    }
}
