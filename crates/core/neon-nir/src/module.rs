//! The top-level NIR container.

use crate::{
    Constant, DataId, Function, FunctionId, GlobalId, HeapType, HeapTypeId, ModuleMetadata,
};

/// Constant bytes stored in the executable, such as the text of a string literal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Data {
    /// The name, unique among the module's data.
    pub name: String,
    /// The contents.
    pub bytes: Vec<u8>,
}

/// A variable that exists for as long as the program runs.
#[derive(Debug, Clone, PartialEq)]
pub struct Global {
    /// The name, unique among the module's globals.
    pub name: String,
    /// The value when the program starts, which also determines the type.
    pub initial: Constant,
}

/// A unit of compilation: heap types, constant data, global variables, functions
/// and metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct Module {
    /// The module name.
    pub name: String,
    /// Information that does not affect execution.
    pub metadata: ModuleMetadata,
    heap_types: Vec<HeapType>,
    data: Vec<Data>,
    globals: Vec<Global>,
    functions: Vec<Function>,
}

impl Module {
    /// Creates an empty module with default metadata.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            metadata: ModuleMetadata::default(),
            heap_types: Vec::new(),
            data: Vec::new(),
            globals: Vec::new(),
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

    /// Adds constant data.
    ///
    /// # Panics
    ///
    /// Panics if there are more than `u32::MAX` entries.
    pub fn add_data(&mut self, name: impl Into<String>, bytes: impl Into<Vec<u8>>) -> DataId {
        let id = DataId::from_index(self.data.len());
        self.data.push(Data {
            name: name.into(),
            bytes: bytes.into(),
        });
        id
    }

    /// Returns constant data.
    #[must_use]
    pub fn data(&self, id: DataId) -> Option<&Data> {
        self.data.get(id.index())
    }

    /// Returns all constant data in identifier order.
    #[must_use]
    pub fn all_data(&self) -> &[Data] {
        &self.data
    }

    /// Adds a global variable.
    ///
    /// # Panics
    ///
    /// Panics if there are more than `u32::MAX` globals.
    pub fn add_global(&mut self, name: impl Into<String>, initial: Constant) -> GlobalId {
        let id = GlobalId::from_index(self.globals.len());
        self.globals.push(Global {
            name: name.into(),
            initial,
        });
        id
    }

    /// Returns a global variable.
    #[must_use]
    pub fn global(&self, id: GlobalId) -> Option<&Global> {
        self.globals.get(id.index())
    }

    /// Returns all global variables in identifier order.
    #[must_use]
    pub fn globals(&self) -> &[Global] {
        &self.globals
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

    /// Returns whether a heap type is another one or, directly or indirectly, declares
    /// it as a supertype.
    #[must_use]
    pub fn is_subtype(&self, heap_type: HeapTypeId, supertype: HeapTypeId) -> bool {
        let mut pending = vec![heap_type];
        let mut seen = Vec::new();
        while let Some(current) = pending.pop() {
            if current == supertype {
                return true;
            }
            if !seen.contains(&current) {
                seen.push(current);
                let supertypes = self.heap_type(current).map(|ty| &ty.supertypes);
                pending.extend(supertypes.into_iter().flatten());
            }
        }
        false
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
