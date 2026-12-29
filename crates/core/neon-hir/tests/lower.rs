//! Tests of the control flow that lowering builds.

use neon_hir::{
    Expression, ExpressionKind, Function, FunctionIndex, Local, LocalId, Program, Statement, Try,
    lower,
};
use neon_nir::{Constant, HeapType, HeapTypeId, HeapTypeKind, Type, verify_module};

const EXCEPTION: HeapTypeId = HeapTypeId::from_raw(0);

fn expression(ty: impl Into<Option<Type>>, kind: ExpressionKind) -> Expression {
    Expression {
        ty: ty.into(),
        kind,
        location: None,
    }
}

fn local(index: usize, ty: Type) -> Expression {
    expression(ty, ExpressionKind::Local(LocalId(index)))
}

fn call(ty: impl Into<Option<Type>>, function: usize) -> Expression {
    expression(
        ty,
        ExpressionKind::Call(FunctionIndex(function), Vec::new()),
    )
}

fn number(value: i32) -> Statement {
    let constant = ExpressionKind::Constant(Constant::I32(value));
    Statement::Return(Some(expression(Type::I32, constant)))
}

fn function(
    name: &str,
    parameters: &[Type],
    result: Option<Type>,
    body: Vec<Statement>,
) -> Function {
    let locals = parameters.iter().enumerate().map(|(index, &ty)| Local {
        name: format!("p{index}"),
        ty,
    });
    Function {
        name: name.to_owned(),
        parameter_count: parameters.len(),
        locals: locals.collect(),
        result,
        is_traced: false,
        is_uninterrupted: false,
        body,
    }
}

/// Lowers functions, the first of which throws, and returns the text of the last one.
fn lowered(functions: Vec<Function>) -> String {
    let null = ExpressionKind::Constant(Constant::NullRef(EXCEPTION));
    let throw = Statement::Throw(expression(Type::Ref(EXCEPTION), null));
    let mut all = vec![function("fail", &[], Some(Type::I32), vec![throw])];
    all.extend(functions);
    let program = Program {
        name: "m".to_owned(),
        source_files: Vec::new(),
        functions: all,
        heap_types: vec![HeapType {
            name: "E".to_owned(),
            supertypes: Vec::new(),
            kind: HeapTypeKind::Object(Vec::new()),
        }],
        globals: Vec::new(),
        entry: Vec::new(),
        exception_type: Some(EXCEPTION),
        call_stack: None,
        threads: None,
    };
    let module = lower(&program).unwrap_or_else(|error| panic!("{error}"));
    verify_module(&module).unwrap_or_else(|errors| panic!("{errors}\n{module}"));
    let text = module.to_string();
    let start = text.rfind("function @").expect("a function is defined");
    text[start..].to_owned()
}

#[test]
fn conditions_lead_to_the_branches_directly() {
    let [a, b, c] = [0, 1, 2].map(|index| Box::new(local(index, Type::Bool)));
    let either = expression(Type::Bool, ExpressionKind::Or(a, b));
    let condition = expression(Type::Bool, ExpressionKind::And(Box::new(either), c));
    let choice = Statement::If {
        condition,
        then_body: vec![number(1)],
        else_body: vec![number(2)],
    };
    let parameters = [Type::Bool; 3];
    let text = lowered(vec![function(
        "f",
        &parameters,
        Some(Type::I32),
        vec![choice],
    )]);
    assert_eq!(
        text,
        "function @f(%p0: bool, %p1: bool, %p2: bool) -> i32 {
entry:
    branch %p0, next, next.2
next:
    branch %p2, then, else
next.2:
    branch %p1, next, else
else:
    %4 = const.i32 2
    return %4
then:
    %3 = const.i32 1
    return %3
}
"
    );
}

#[test]
fn conditions_that_assign_variables_keep_their_values() {
    let assign = ExpressionKind::Assign(LocalId(1), Box::new(local(0, Type::Bool)));
    let condition = ExpressionKind::Or(
        Box::new(local(0, Type::Bool)),
        Box::new(expression(Type::Bool, assign)),
    );
    let choice = Statement::If {
        condition: expression(Type::Bool, condition),
        then_body: Vec::new(),
        else_body: Vec::new(),
    };
    let result = Statement::Return(Some(local(1, Type::Bool)));
    let body = vec![choice, result];
    let text = lowered(vec![function(
        "f",
        &[Type::Bool; 2],
        Some(Type::Bool),
        body,
    )]);
    assert!(text.contains("end(%p0, %p1)"), "{text}");
}

#[test]
fn callers_find_out_about_exceptions_of_calls_that_are_returned() {
    let body = vec![Statement::Return(Some(call(Type::I32, 0)))];
    let text = lowered(vec![function("f", &[], Some(Type::I32), body)]);
    assert_eq!(
        text,
        "function @f() -> i32 {
entry:
    %0 = call @fail()
    return %0
}
"
    );
    // The same without a value.
    let body = vec![
        Statement::Expression(call(None, 1)),
        Statement::Return(None),
    ];
    let nothing = vec![Statement::Expression(call(Type::I32, 0))];
    let functions = vec![
        function("g", &[], None, nothing),
        function("f", &[], None, body),
    ];
    assert!(!lowered(functions).contains("branch"));
}

#[test]
fn handlers_still_find_out_about_exceptions_of_calls_that_are_returned() {
    let statement = Statement::Try(Box::new(Try {
        body: vec![Statement::Return(Some(call(Type::I32, 0)))],
        exception: LocalId(0),
        handler: vec![number(7)],
    }));
    let parameters = [Type::Ref(EXCEPTION)];
    let text = lowered(vec![function(
        "f",
        &parameters,
        Some(Type::I32),
        vec![statement],
    )]);
    assert!(text.contains("branch"), "{text}");
}

#[test]
fn calls_that_never_return_need_no_check() {
    let body = vec![
        Statement::Expression(call(Type::I32, 0)),
        Statement::Unreachable,
    ];
    let text = lowered(vec![function("f", &[], Some(Type::I32), body)]);
    assert_eq!(
        text,
        "function @f() -> i32 {
entry:
    %0 = call @fail()
    jump propagate
propagate:
    %1 = const.i32 0
    return %1
}
"
    );
}
