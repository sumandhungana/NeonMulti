//! Checks text that `+` joins, and printing.

use neon_abi::runtime;
use neon_hir as hir;
use neon_nir::IntPredicate;

use crate::ast::{BinaryOp, Expression, ExpressionKind};
use crate::check::{Joined, MethodChecker, Piece, Result};
use crate::classes::ClassIndex;
use crate::error::Position;
use crate::types::JavaType;
use crate::values::{
    add_pieces, compare, constant, convert, expression, join, print_text, print_value,
    runtime_statement, sequence, string,
};
impl<'c, 'a> MethodChecker<'c, 'a> {
    /// Whether a call prints to standard output, which needs no object. Other methods of
    /// `System.out` are those of the library's class.
    pub(crate) fn is_standard_output(&self, qualifier: &[String], method: &str) -> bool {
        qualifier == ["System", "out"]
            && matches!(method, "print" | "println")
            && !self.classes.is_redefined("System", self.class)
    }

    pub(crate) fn print(
        &mut self,
        position: Position,
        name: &str,
        arguments: &'a [Expression],
    ) -> Result<Vec<hir::Statement>> {
        let ends_line = match name {
            "println" => true,
            "print" => false,
            _ => return position.unsupported(format!("`System.out.{name}`")),
        };
        let pieces = match arguments {
            [] if ends_line => Vec::new(),
            [argument] => {
                let joined = if matches!(argument.kind, ExpressionKind::Switch(_)) {
                    let (ty, value) = self.argument(argument)?;
                    Joined::Value(ty, value)
                } else {
                    self.joined(argument)?
                };
                match joined {
                    Joined::Text(pieces) => pieces,
                    Joined::Value(ty, value) => vec![Piece::Value(ty, value)],
                }
            }
            _ => {
                return position.semantic(format!("`{name}` does not take these arguments"));
            }
        };

        self.print_pieces(position, name, pieces)
    }

    /// Prints values that are already checked, for `System.out::println`.
    pub(crate) fn print_values(
        &mut self,
        position: Position,
        name: &str,
        values: Vec<(JavaType, hir::Expression)>,
    ) -> Result<Vec<hir::Statement>> {
        let is_valid = match name {
            "println" => values.len() <= 1,
            "print" => values.len() == 1,
            _ => return position.unsupported(format!("`System.out.{name}`")),
        };
        if !is_valid {
            return position.semantic(format!("`{name}` does not take these arguments"));
        }
        let pieces = values.into_iter();
        let pieces = pieces.map(|(ty, value)| Piece::Value(ty, value)).collect();
        self.print_pieces(position, name, pieces)
    }

    fn print_pieces(
        &mut self,
        position: Position,
        name: &str,
        pieces: Vec<Piece>,
    ) -> Result<Vec<hir::Statement>> {
        let ends_line = name == "println";
        // Printing the parts one by one saves creating a string.
        let mut statements = Vec::new();
        let mut calls = Vec::new();
        let is_joined = pieces.len() > 1;
        for piece in pieces {
            match piece {
                Piece::Text(units) if units.is_empty() => {}
                Piece::Text(units) => calls.push(print_text(&units)),
                Piece::Value(ty, mut value) => {
                    let mut ty = ty.erased();
                    if matches!(ty, JavaType::Class(_)) {
                        value = self.text_of(ty, value, position)?;
                        ty = JavaType::String;
                    }
                    if ty == JavaType::Null {
                        return position.semantic(format!("`{name}(null)` is ambiguous"));
                    }
                    if ty.element() == Some(JavaType::Char) {
                        value = self.hold(ty, value, &mut statements);
                        statements.push(self.check_null(&value)?);
                        let arguments = vec![value];
                        let function = &runtime::JAVA_FROM_CHARS;
                        let kind = hir::ExpressionKind::RuntimeCall(function, arguments);
                        value = expression(JavaType::String.nir(), kind);
                        calls.push(print_value(JavaType::String, value));
                        continue;
                    }
                    if ty.element().is_some() {
                        return position.unsupported(format!("printing a value of type {ty}"));
                    }
                    // Joined text is complete before any of it is printed, so all
                    // values are computed first.
                    if is_joined {
                        value = self.hold(ty, value, &mut statements);
                    }
                    calls.push(print_value(ty, value));
                }
            }
        }
        statements.append(&mut calls);
        if ends_line {
            statements.push(runtime_statement(&runtime::PRINT_LINE, Vec::new()));
        }
        Ok(statements)
    }

    /// Checks an expression, keeping the parts of text that `+` joins separate.
    pub(crate) fn joined(&mut self, source: &'a Expression) -> Result<Joined> {
        let ExpressionKind::Binary(BinaryOp::Add, lhs, rhs) = &source.kind else {
            let (ty, value) = self.expression(source)?;
            return Ok(Joined::Value(ty, value));
        };
        let position = source.position;
        match (self.joined(lhs)?, self.joined(rhs)?) {
            (Joined::Value(left, lhs), Joined::Value(right, rhs))
                if left != JavaType::String && right != JavaType::String =>
            {
                let (ty, mut value) =
                    self.binary(position, BinaryOp::Add, (left, lhs), (right, rhs))?;
                value.location = self.location(position);
                Ok(Joined::Value(ty, value))
            }
            (lhs, rhs) => {
                let mut pieces = Vec::new();
                for operand in [lhs, rhs] {
                    add_pieces(operand, position, &mut pieces)?;
                }
                Ok(Joined::Text(pieces))
            }
        }
    }

    /// Creates a string from its parts.
    pub(crate) fn text(
        &mut self,
        pieces: Vec<Piece>,
        position: Position,
    ) -> Result<hir::Expression> {
        if let [Piece::Text(units)] = &pieces[..] {
            return Ok(string(units));
        }
        if self.is_probing {
            return position.semantic("this text is not constant");
        }
        let is_single = pieces.len() == 1;
        let mut text = None;
        for piece in pieces {
            let part = match piece {
                Piece::Text(units) => string(&units),
                Piece::Value(ty, value) => self.text_of(ty, value, position)?,
            };
            text = Some(match text {
                Some(text) => join(text, part),
                None => part,
            });
        }
        let text = text.unwrap_or_else(|| string(&[]));
        // Joining always creates a new string, even with an empty one.
        Ok(if is_single {
            join(text, string(&[]))
        } else {
            text
        })
    }

    /// Converts a value to a string as `+` does.
    pub(crate) fn text_of(
        &mut self,
        ty: JavaType,
        value: hir::Expression,
        position: Position,
    ) -> Result<hir::Expression> {
        let ty = ty.erased();
        let (function, value) = match ty {
            JavaType::Float => (&runtime::JAVA_TEXT_F32, value),
            JavaType::Double => (&runtime::JAVA_TEXT_F64, value),
            JavaType::Boolean | JavaType::Char | JavaType::String => {
                return Ok(self.library_call("$String", "of", &[ty], vec![value]));
            }
            JavaType::Class(class) => {
                let index = ClassIndex(class.index as usize);
                let methods = self.classes.methods(index, "toString");
                let is_plain = |&&method: &&(ClassIndex, usize)| {
                    self.classes.method(method).parameters.is_empty()
                };
                let Some(&method) = methods.iter().find(is_plain) else {
                    return position.semantic(format!("{ty} has no `toString`"));
                };
                let mut statements = Vec::new();
                let object = self.hold(ty, value, &mut statements);
                let null = constant(ty.zero());
                let is_null = compare(IntPredicate::Eq, object.clone(), null);
                let text = self.virtual_call(index, method, object, Vec::new());
                let text = self.library_call("$String", "of", &[JavaType::String], vec![text]);
                let null = string(&"null".encode_utf16().collect::<Vec<_>>());
                let kind = hir::ExpressionKind::Conditional(
                    Box::new(is_null),
                    Box::new(null),
                    Box::new(text),
                );
                return Ok(sequence(
                    statements,
                    expression(JavaType::String.nir(), kind),
                ));
            }
            _ => (&runtime::JAVA_TEXT_I64, convert(value, ty, JavaType::Long)),
        };
        let kind = hir::ExpressionKind::RuntimeCall(function, vec![value]);
        Ok(expression(JavaType::String.nir(), kind))
    }
}
