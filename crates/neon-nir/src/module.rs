//! The top-level NIR container.

use crate::{Function, FunctionId, HeapType, HeapTypeId, ModuleMetadata};

/// A unit of compilation: heap types, functions and metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct Module {
    /// The module name.
    pub name: String,
    /// Information that does not affect execution.
    pub metadata: ModuleMetadata,
    heap_types: Vec<HeapType>,
    functions: Vec<Function>,
}

impl Module {
    /// Creates an empty module with default metadata.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            metadata: ModuleMetadata::default(),
            heap_types: Vec::new(),
            functions: Vec::new(),
        }
    }

    /// Adds a heap type.
    ///
    /// # Panics
    ///
    /// Panics if there are more than `u32::MAX` heap types.
    pub fn add_heap_type(&mut self, heap_type: HeapType) -> HeapTypeId {
        let id = HeapTypeId::from_index(self.heap_types.len());
        self.heap_types.push(heap_type);
        id
    }

    /// Adds a function.
    ///
    /// For recursion, add the function first and fill in its body through
    /// [`Module::function_mut`].
    ///
    /// # Panics
    ///
    /// Panics if there are more than `u32::MAX` functions.
    pub fn add_function(&mut self, function: Function) -> FunctionId {
        let id = FunctionId::from_index(self.functions.len());
        self.functions.push(function);
        id
    }

    /// Returns a heap type.
    #[must_use]
    pub fn heap_type(&self, id: HeapTypeId) -> Option<&HeapType> {
        self.heap_types.get(id.index())
    }

    /// Returns a heap type for modification, such as to make it recursive.
    pub fn heap_type_mut(&mut self, id: HeapTypeId) -> Option<&mut HeapType> {
        self.heap_types.get_mut(id.index())
    }

    /// Returns all heap types in identifier order.
    #[must_use]
    pub fn heap_types(&self) -> &[HeapType] {
        &self.heap_types
    }

    /// Returns a function.
    #[must_use]
    pub fn function(&self, id: FunctionId) -> Option<&Function> {
        self.functions.get(id.index())
    }

    /// Returns a function for modification.
    pub fn function_mut(&mut self, id: FunctionId) -> Option<&mut Function> {
        self.functions.get_mut(id.index())
    }

    /// Returns all functions in identifier order.
    #[must_use]
    pub fn functions(&self) -> &[Function] {
        &self.functions
    }
}
