//! Functions, SSA values and basic blocks.

use crate::{BlockId, Instruction, InstructionKind, Terminator, Type, ValueId};

/// The parameter and result types of a function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    /// The parameter types.
    pub parameters: Vec<Type>,
    /// The result type, or `None` if the function returns nothing.
    pub result: Option<Type>,
}

impl Signature {
    /// Creates a signature.
    pub fn new(parameters: impl IntoIterator<Item = Type>, result: Option<Type>) -> Self {
        Self {
            parameters: parameters.into_iter().collect(),
            result,
        }
    }
}

/// Where a function's implementation comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FunctionKind {
    /// Implemented by NIR in this module.
    Defined,
    /// Implemented elsewhere and called through the native ABI.
    External,
    /// A NeonMulti runtime service, called with
    /// [`InstructionKind::RuntimeCall`].
    Runtime,
}

/// The type and optional debug name of an SSA value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueData {
    /// The value's type.
    pub ty: Type,
    /// A name for readable output. It has no meaning and need not be unique.
    pub name: Option<String>,
}

/// A straight-line sequence of instructions ended by a terminator.
#[derive(Debug, Clone, PartialEq)]
pub struct BasicBlock {
    /// A label for readable output. It has no meaning and need not be unique.
    pub name: Option<String>,
    /// Values received from predecessors; these take the place of phis.
    pub parameters: Vec<ValueId>,
    /// The instructions in execution order.
    pub instructions: Vec<Instruction>,
    /// How control leaves the block. `None` only while under construction.
    pub terminator: Option<Terminator>,
}

/// A function definition or declaration.
///
/// The first block added is the entry block. Function parameters are SSA values
/// visible in every block, so the entry block has no parameters of its own.
///
/// Methods that modify a function panic when given an identifier the function
/// did not issue, since that is a bug in the calling compiler pass. Read-only
/// accessors return `None` instead.
#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    /// The symbol name, unique within the module.
    pub name: String,
    kind: FunctionKind,
    signature: Signature,
    parameters: Vec<ValueId>,
    values: Vec<ValueData>,
    blocks: Vec<BasicBlock>,
}

impl Function {
    /// Creates a function to be defined in this module, initially with no blocks.
    pub fn new(name: impl Into<String>, signature: Signature) -> Self {
        Self::with_kind(name, signature, FunctionKind::Defined)
    }

    /// Declares a function implemented outside this module.
    pub fn external(name: impl Into<String>, signature: Signature) -> Self {
        Self::with_kind(name, signature, FunctionKind::External)
    }

    /// Declares a function provided by the NeonMulti runtime.
    pub fn runtime(name: impl Into<String>, signature: Signature) -> Self {
        Self::with_kind(name, signature, FunctionKind::Runtime)
    }

    fn with_kind(name: impl Into<String>, signature: Signature, kind: FunctionKind) -> Self {
        let mut function = Self {
            name: name.into(),
            kind,
            signature,
            parameters: Vec::new(),
            values: Vec::new(),
            blocks: Vec::new(),
        };
        for index in 0..function.signature.parameters.len() {
            let parameter = function.add_value(function.signature.parameters[index]);
            function.parameters.push(parameter);
        }
        function
    }

    /// Returns where the implementation comes from.
    #[must_use]
    pub const fn kind(&self) -> FunctionKind {
        self.kind
    }

    /// Returns the signature.
    #[must_use]
    pub const fn signature(&self) -> &Signature {
        &self.signature
    }

    /// Returns the SSA values holding the function's arguments.
    #[must_use]
    pub fn parameters(&self) -> &[ValueId] {
        &self.parameters
    }

    /// Returns the type and name of a value.
    #[must_use]
    pub fn value(&self, id: ValueId) -> Option<&ValueData> {
        self.values.get(id.index())
    }

    /// Returns all values in identifier order.
    #[must_use]
    pub fn values(&self) -> &[ValueData] {
        &self.values
    }

    /// Returns a block.
    #[must_use]
    pub fn block(&self, id: BlockId) -> Option<&BasicBlock> {
        self.blocks.get(id.index())
    }

    /// Returns a block for modification.
    pub fn block_mut(&mut self, id: BlockId) -> Option<&mut BasicBlock> {
        self.blocks.get_mut(id.index())
    }

    /// Returns all blocks in identifier order, starting with the entry block.
    #[must_use]
    pub fn blocks(&self) -> &[BasicBlock] {
        &self.blocks
    }

    /// Appends an empty block with the given label.
    ///
    /// # Panics
    ///
    /// Panics if there are more than `u32::MAX` blocks.
    pub fn add_block(&mut self, name: impl Into<String>) -> BlockId {
        let id = BlockId::from_index(self.blocks.len());
        self.blocks.push(BasicBlock {
            name: Some(name.into()),
            parameters: Vec::new(),
            instructions: Vec::new(),
            terminator: None,
        });
        id
    }

    /// Appends a parameter to a block.
    ///
    /// # Panics
    ///
    /// Panics if `block` does not exist.
    pub fn add_block_parameter(&mut self, block: BlockId, ty: Type) -> ValueId {
        let value = self.add_value(ty);
        self.expect_block(block).parameters.push(value);
        value
    }

    /// Allocates a value that nothing defines yet.
    ///
    /// Prefer [`Function::push_value`] unless a pass has to separate the two
    /// steps.
    ///
    /// # Panics
    ///
    /// Panics if there are more than `u32::MAX` values.
    pub fn add_value(&mut self, ty: Type) -> ValueId {
        let id = ValueId::from_index(self.values.len());
        self.values.push(ValueData { ty, name: None });
        id
    }

    /// Sets the debug name of a value.
    ///
    /// # Panics
    ///
    /// Panics if `value` does not exist.
    pub fn set_value_name(&mut self, value: ValueId, name: impl Into<String>) {
        self.values[value.index()].name = Some(name.into());
    }

    /// Appends an instruction that produces a value of type `ty`.
    ///
    /// # Panics
    ///
    /// Panics if `block` does not exist.
    pub fn push_value(&mut self, block: BlockId, kind: InstructionKind, ty: Type) -> ValueId {
        let result = self.add_value(ty);
        self.push_instruction(
            block,
            Instruction {
                result: Some(result),
                kind,
                location: None,
            },
        );
        result
    }

    /// Appends an instruction that produces no value.
    ///
    /// # Panics
    ///
    /// Panics if `block` does not exist.
    pub fn push_effect(&mut self, block: BlockId, kind: InstructionKind) {
        self.push_instruction(
            block,
            Instruction {
                result: None,
                kind,
                location: None,
            },
        );
    }

    /// Appends a complete instruction, including its source location.
    ///
    /// # Panics
    ///
    /// Panics if `block` does not exist.
    pub fn push_instruction(&mut self, block: BlockId, instruction: Instruction) {
        self.expect_block(block).instructions.push(instruction);
    }

    /// Sets how control leaves a block, replacing any previous terminator.
    ///
    /// # Panics
    ///
    /// Panics if `block` does not exist.
    pub fn set_terminator(&mut self, block: BlockId, terminator: impl Into<Terminator>) {
        self.expect_block(block).terminator = Some(terminator.into());
    }

    fn expect_block(&mut self, block: BlockId) -> &mut BasicBlock {
        &mut self.blocks[block.index()]
    }
}
