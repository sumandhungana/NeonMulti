//! Builds the smallest useful NIR program, verifies it and prints it.

use neon_nir::{
    Constant, Function, InstructionKind, Module, Signature, TerminatorKind, Type, VerifyErrors,
    verify_module,
};

fn main() -> Result<(), VerifyErrors> {
    let mut main = Function::new("main", Signature::new([], Some(Type::I32)));
    let entry = main.add_block("entry");
    let result = main.push_value(entry, InstructionKind::Const(Constant::I32(0)), Type::I32);
    main.set_value_name(result, "result");
    main.set_terminator(entry, TerminatorKind::Return(Some(result)));

    let mut module = Module::new("hello");
    module.add_function(main);

    verify_module(&module)?;
    print!("{module}");
    Ok(())
}
