//! Turns class files into the declarations that the parser creates for source code. The bodies
//! of methods stay bytecode.

use std::collections::HashSet;
use std::sync::Arc;

use crate::ast::{self, Access, BaseType, StatementKind, TypeName};
use crate::error::{JavaError, Position};
use crate::types::JavaType;

use super::class_file::{
    ACC_ABSTRACT, ACC_BRIDGE, ACC_FINAL, ACC_INTERFACE, ACC_NATIVE, ACC_PRIVATE, ACC_PROTECTED,
    ACC_PUBLIC, ACC_STATIC, ACC_SYNCHRONIZED, ClassFile, Constant, Method, Problem,
};

use super::instructions::{Instruction, Operation, decode};

type Result<T> = std::result::Result<T, Problem>;

const BAD_TYPE: Problem = Problem::Damaged("a type is not valid");

/// Reads a type at the start of a descriptor, such as `[I` or `Ljava/lang/String;`. Returns what
/// follows as well.
fn type_name(descriptor: &str, position: Position) -> Result<(TypeName, &str)> {
    let element = descriptor.trim_start_matches('[');
    let dimensions = descriptor.len() - element.len();
    let mut rest = element.chars();
    let base = match rest.next() {
        Some('Z') => JavaType::Boolean,
        Some('B') => JavaType::Byte,
        Some('S') => JavaType::Short,
        Some('C') => JavaType::Char,
        Some('I') => JavaType::Int,
        Some('J') => JavaType::Long,
        Some('F') => JavaType::Float,
        Some('D') => JavaType::Double,
        Some('L') => {
            let (name, rest) = rest.as_str().split_once(';').ok_or(BAD_TYPE)?;
            return Ok((class_name(name, dimensions, position), rest));
        }
        _ => return Err(BAD_TYPE),
    };
    let ty = TypeName {
        position,
        base: BaseType::Basic(base),
        arguments: None,
        outer: None,
        dimensions,
    };
    Ok((ty, rest.as_str()))
}

fn class_name(name: &str, dimensions: usize, position: Position) -> TypeName {
    let base = if name == "java/lang/String" {
        BaseType::Basic(JavaType::String)
    } else {
        BaseType::Compiled(name.to_owned())
    };
    TypeName {
        position,
        base,
        arguments: None,
        outer: None,
        dimensions,
    }
}

/// Reads the type of a field.
pub(super) fn field_type(descriptor: &str, position: Position) -> Result<TypeName> {
    match type_name(descriptor, position)? {
        (ty, "") => Ok(ty),
        _ => Err(BAD_TYPE),
    }
}

/// The type of a class as code names it, which is a descriptor for arrays.
pub(super) fn reference_type(name: &str, position: Position) -> Result<TypeName> {
    if name.starts_with('[') {
        field_type(name, position)
    } else {
        Ok(class_name(name, 0, position))
    }
}

/// Reads the types of a method's parameters, and of its result if it has one.
pub(super) fn method_types(
    descriptor: &str,
    position: Position,
) -> Result<(Vec<TypeName>, Option<TypeName>)> {
    let mut rest = descriptor.strip_prefix('(').ok_or(BAD_TYPE)?;
    let mut parameters = Vec::new();
    while !rest.starts_with(')') {
        let ty;
        (ty, rest) = type_name(rest, position)?;
        parameters.push(ty);
    }
    let result = match &rest[1..] {
        "V" => None,
        result => Some(field_type(result, position)?),
    };
    Ok((parameters, result))
}

/// The names of all classes that a class file mentions, in no particular order.
pub(super) fn mentioned(class: &ClassFile) -> Result<Vec<String>> {
    let mut names = Vec::new();
    let mut add = |ty: TypeName| {
        if let BaseType::Compiled(name) = ty.base {
            names.push(name);
        }
    };
    let start = Position {
        file: 0,
        line: 1,
        column: 1,
    };
    let members = class.fields.iter().map(|field| &field.descriptor);
    let members = members.chain(class.methods.iter().map(|method| &method.descriptor));
    let mut descriptors: Vec<String> = members.cloned().collect();
    for constant in class.constants.iter() {
        match constant {
            Constant::Class(name) => {
                add(reference_type(&class.constants.text(*name)?, start)?);
            }
            Constant::NameAndType(_, descriptor) => {
                descriptors.push(class.constants.text(*descriptor)?);
            }
            _ => {}
        }
    }
    for descriptor in descriptors {
        if descriptor.starts_with('(') {
            let (parameters, result) = method_types(&descriptor, start)?;
            parameters.into_iter().chain(result).for_each(&mut add);
        } else {
            add(field_type(&descriptor, start)?);
        }
    }
    Ok(names)
}

/// Splits a name into those of the package and of the class.
pub(super) fn split_name(name: &str) -> (Vec<String>, String) {
    match name.rsplit_once('/') {
        Some((package, class)) => (
            package.split('/').map(str::to_owned).collect(),
            class.into(),
        ),
        None => (Vec::new(), name.to_owned()),
    }
}

const fn access(flags: u16) -> Access {
    if flags & ACC_PUBLIC != 0 {
        Access::Public
    } else if flags & ACC_PROTECTED != 0 {
        Access::Protected
    } else if flags & ACC_PRIVATE != 0 {
        Access::Private
    } else {
        Access::Package
    }
}

/// Creates the file that a class file stands for. Each is a file of its own, also if its class was
/// nested in the source code.
pub(super) fn declare(
    class: ClassFile,
    start: Position,
) -> std::result::Result<ast::File, JavaError> {
    let (package, name) = split_name(&class.name);
    let is_enum = class.superclass.as_deref() == Some("java/lang/Enum");
    let at = |problem: Problem| problem.at(start);
    let superclass = class.superclass.as_deref();
    let superclass =
        superclass.filter(|&name| name != "java/lang/Object" && !is_interface(&class) && !is_enum);
    let interfaces = class.interfaces.iter();
    let mut declared = ast::Class {
        simple_name: name.clone(),
        name,
        is_inner: false,
        environment: String::new(),
        position: start,
        // Records do not need to be more than classes, since they have all their methods.
        form: if is_enum {
            ast::ClassForm::Enum
        } else {
            ast::ClassForm::Plain
        },
        access: access(class.flags),
        type_parameters: Vec::new(),
        is_interface: is_interface(&class),
        is_abstract: is_interface(&class) || class.flags & ACC_ABSTRACT != 0,
        is_final: class.flags & ACC_FINAL != 0,
        is_sealed: false,
        is_open: false,
        permits: Vec::new(),
        superclass: superclass.map(|name| class_name(name, 0, start)),
        interfaces: interfaces.map(|name| class_name(name, 0, start)).collect(),
        fields: fields(&class, start).map_err(at)?,
        static_blocks: Vec::new(),
        instance_blocks: Vec::new(),
        constructors: Vec::new(),
        methods: Vec::new(),
        nested: Vec::new(),
    };
    let mut methods = class.methods;
    // Methods that only differ in their result come from the compiler, for overriding ones with
    // another result. The source code has only one of them.
    methods.retain(|method| !is_forwarding(method));
    if !declared.is_abstract
        && methods
            .iter()
            .any(|method| method.flags & ACC_ABSTRACT != 0)
    {
        return Err(at(Problem::Damaged(
            "a method is abstract, but its class is not",
        )));
    }
    let mut known = HashSet::new();
    for mut method in methods {
        let line = method.code.as_ref().map_or(0, |code| code.line(0));
        let position = Position {
            line: line.max(1),
            ..start
        };
        if method.name == "<clinit>" {
            let code = method.code.take();
            declared.static_blocks.extend(code.map(|code| ast::Block {
                position,
                field_count: declared.fields.len(),
                body: vec![statement(code, position)],
            }));
            continue;
        }
        let parameters = method.descriptor.split(')').next().unwrap_or_default();
        if !known.insert((method.name.clone(), parameters.to_owned())) {
            continue;
        }
        let is_constructor = method.name == "<init>";
        let declaration = self::method(method, position).map_err(at)?;
        if !is_constructor {
            declared.methods.push(declaration);
            continue;
        }
        if declaration.is_static || declaration.result.is_some() {
            return Err(at(Problem::Damaged("a constructor is not one")));
        }
        declared.constructors.push(ast::Constructor {
            position,
            access: declaration.access,
            parameters: declaration.parameters,
            throws: Vec::new(),
            body: declaration.body.unwrap_or_default(),
            problem: declaration.problem,
        });
    }
    Ok(ast::File {
        package,
        imports: Vec::new(),
        classes: vec![declared],
        annotations: Vec::new(),
        is_dependency: true,
        failure: None,
        trace_name: Some(
            class
                .source_file
                .unwrap_or_else(|| "Unknown Source".to_owned()),
        ),
    })
}

/// Whether a method was added by the compiler and only calls one with the same name and parameters,
/// here or in a superclass.
fn is_forwarding(method: &Method) -> bool {
    let Some(code) = method
        .code
        .as_ref()
        .filter(|_| method.flags & ACC_BRIDGE != 0)
    else {
        return false;
    };
    let parameters = |descriptor: &str| descriptor.split(')').next().map(str::to_owned);
    let is_same = |instruction: &Instruction| match instruction.operation {
        Operation::InvokeVirtual(index)
        | Operation::InvokeSpecial(index)
        | Operation::InvokeStatic(index) => code.constants.member(index).is_ok_and(|member| {
            member.name == method.name
                && parameters(&member.descriptor) == parameters(&method.descriptor)
        }),
        _ => false,
    };
    decode(&code.bytes).is_ok_and(|instructions| instructions.iter().any(is_same))
}

const fn is_interface(class: &ClassFile) -> bool {
    class.flags & ACC_INTERFACE != 0
}

fn statement(code: super::Code, position: Position) -> ast::Statement {
    ast::Statement {
        position,
        kind: StatementKind::Compiled(Arc::new(code)),
    }
}

fn fields(class: &ClassFile, position: Position) -> Result<Vec<ast::Field>> {
    let mut fields: Vec<ast::Field> = Vec::new();
    for field in &class.fields {
        // Bytecode can have several with the same name. Code finds out that one is missing.
        if fields.iter().any(|other| other.name == field.name) {
            continue;
        }
        let is_static = field.flags & ACC_STATIC != 0;
        let ty = field_type(&field.descriptor, position)?;
        let value = field.value.filter(|_| is_static);
        let value = value.map(|index| {
            let literal = match (class.constants.get(index)?, &ty.base, ty.dimensions) {
                (Constant::Integer(value), BaseType::Basic(ty), 0) => match ty {
                    JavaType::Boolean => ast::Literal::Boolean(value & 1 != 0),
                    JavaType::Char => ast::Literal::Char(value.cast_unsigned() as u16),
                    // Smaller types accept constants that fit.
                    JavaType::Byte => ast::Literal::Int((*value as i8).into()),
                    JavaType::Short => ast::Literal::Int((*value as i16).into()),
                    JavaType::Int => ast::Literal::Int(*value),
                    _ => return Err(BAD_VALUE),
                },
                (Constant::Long(value), BaseType::Basic(JavaType::Long), 0) => {
                    ast::Literal::Long(*value)
                }
                (Constant::Float(value), BaseType::Basic(JavaType::Float), 0) => {
                    ast::Literal::Float(*value)
                }
                (Constant::Double(value), BaseType::Basic(JavaType::Double), 0) => {
                    ast::Literal::Double(*value)
                }
                (Constant::String(text), BaseType::Basic(JavaType::String), 0) => {
                    ast::Literal::Text(class.constants.units(*text)?.to_vec())
                }
                _ => return Err(BAD_VALUE),
            };
            let kind = ast::ExpressionKind::Literal(literal);
            Ok(ast::Expression {
                position,
                kind,
                depth: 0,
            })
        });
        let value = value.transpose()?;
        fields.push(ast::Field {
            name: field.name.clone(),
            position,
            access: access(field.flags),
            // Bytecode was already checked to assign each field once.
            is_final: value.is_some() && field.flags & ACC_FINAL != 0,
            is_static,
            ty,
            value,
        });
    }
    Ok(fields)
}

const BAD_VALUE: Problem = Problem::Damaged("a field has a value of another type");

fn method(mut method: Method, position: Position) -> Result<ast::Method> {
    let (parameters, result) = method_types(&method.descriptor, position)?;
    let is_static = method.flags & ACC_STATIC != 0;
    let is_abstract = method.flags & ACC_ABSTRACT != 0;
    let is_native = method.flags & ACC_NATIVE != 0;
    let problem = is_native.then(|| Problem::Unsupported("native methods".to_owned()).at(position));
    if let Some(code) = &mut method.code {
        code.is_synchronized = method.flags & ACC_SYNCHRONIZED != 0;
    }
    let body = method.code.map(|code| statement(code, position));
    let parameters = parameters.into_iter().enumerate();
    Ok(ast::Method {
        name: method.name,
        position,
        access: access(method.flags),
        is_static,
        is_abstract,
        is_final: method.flags & ACC_FINAL != 0,
        override_position: None,
        type_parameters: Vec::new(),
        parameters: parameters
            .map(|(index, ty)| ast::Parameter {
                name: format!("parameter {index}"),
                position,
                is_final: true,
                ty,
                is_variable: false,
            })
            .collect(),
        result,
        throws: Vec::new(),
        // Without one, it would be a method of the runtime.
        body: (!is_abstract).then(|| body.into_iter().collect()),
        problem,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptors_are_read_completely() {
        let start = Position {
            file: 0,
            line: 1,
            column: 1,
        };
        let types = |descriptor| {
            let (parameters, result) = method_types(descriptor, start)?;
            let describe = |ty: &TypeName| format!("{:?} {}", ty.base, ty.dimensions);
            let types = parameters.iter().chain(&result).map(describe);
            Ok(types.collect::<Vec<_>>())
        };
        let expected = ["Basic(Int) 0", "Basic(String) 2", "Compiled(\"a/B$C\") 0"];
        assert_eq!(
            types("(I[[Ljava/lang/String;)La/B$C;"),
            Ok(expected.map(str::to_owned).to_vec())
        );
        assert_eq!(types("()V"), Ok(Vec::new()));
        for damaged in ["", "I", "(", "()", "(V)V", "()VV", "(La)V", "([)V", "()é"] {
            assert_eq!(types(damaged), Err(BAD_TYPE), "{damaged}");
        }
    }
}
