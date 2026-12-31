//! The classes of a program and of the library, with their fields and methods.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use neon_abi::runtime::{self, RuntimeFunction};
use neon_hir::ExpressionKind;
use neon_hir::{self as hir, FunctionIndex, GlobalIndex};
use neon_nir::{Constant, FieldIndex, HeapType, HeapTypeKind};

use crate::ast::{self, Access};
use crate::check::without_number;
use crate::check::{MethodChecker, check_bounds};
use crate::error::{JavaError, Position};
use crate::generics::{self, Side};
use crate::packages::Packages;
use crate::types::{self, ClassType, JavaType, OBJECT, VariableType};

/// The position of a class in [`Classes::list`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct ClassIndex(pub(crate) usize);

/// The class `Object`.
pub(crate) const OBJECT_CLASS: ClassIndex = ClassIndex(0);

/// How a method is called.
enum Target {
    /// A function that is compiled once something requests it.
    Function(Cell<Option<FunctionIndex>>),
    /// A function of the runtime.
    Runtime(&'static RuntimeFunction),
    /// An operation that the compiler generates.
    Intrinsic(Intrinsic),
}

/// An operation on strings that library code cannot express in Java.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Intrinsic {
    /// The length.
    Units,
    /// The code unit at a position within bounds.
    Unit,
}

/// The code that a function is compiled from.
#[derive(Clone, Copy)]
pub(crate) enum Code<'a> {
    Method(&'a ast::Method),
    /// `None` for the constructor of a class that declares none.
    Constructor(Option<&'a ast::Constructor>),
    /// The initial values of static fields.
    Initializer,
    /// The choice between the methods that override one, given by its class and
    /// position, for the objects that a class describes.
    Dispatch(ClassIndex, usize),
    /// A lambda expression or method reference, by its number.
    Lambda(usize),
    /// A method that returns the name of an object's class.
    TypeName,
    /// A method that returns the names of functions for stack traces.
    Describe,
    /// A method that checks whether an array can hold an object.
    CheckStore,
    /// A method that returns the constants of the enum with a name.
    EnumConstants,
}

/// A method or constructor.
pub(crate) struct Method<'a> {
    pub(crate) name: &'a str,
    /// The type variables.
    pub(crate) variables: Vec<JavaType>,
    pub(crate) parameters: Vec<JavaType>,
    pub(crate) result: Option<JavaType>,
    pub(crate) access: Access,
    pub(crate) is_static: bool,
    pub(crate) is_abstract: bool,
    pub(crate) is_final: bool,
    /// Whether the last parameter takes any number of arguments.
    pub(crate) is_variable: bool,
    /// The exceptions that it declares.
    pub(crate) throws: Vec<JavaType>,
    /// Why it cannot be called. This only happens in dependencies.
    pub(crate) problem: Option<JavaError>,
    code: Code<'a>,
    target: Target,
}

impl Method<'_> {
    pub(crate) fn is_private(&self) -> bool {
        self.access == Access::Private
    }
}

pub(crate) struct Field<'a> {
    pub(crate) source: &'a ast::Field,
    pub(crate) ty: JavaType,
    /// Why it cannot be used. This only happens in dependencies.
    pub(crate) problem: Option<JavaError>,
    /// The value, if the field is a constant in the sense of the language.
    pub(crate) constant: Option<ExpressionKind>,
    /// The initial value, if it is a constant expression or `null`.
    initial: Option<ExpressionKind>,
    /// The variable of a static field, unless it is a constant.
    pub(crate) global: Option<GlobalIndex>,
    /// The position in the object of an instance field.
    pub(crate) member: Option<FieldIndex>,
}

pub(crate) struct Class<'a> {
    pub(crate) source: &'a ast::Class,
    /// The class this one extends. `None` only for `Object`.
    pub(crate) superclass: Option<ClassIndex>,
    pub(crate) interfaces: Vec<ClassIndex>,
    /// The type variables.
    pub(crate) parameters: Vec<JavaType>,
    /// Those of each method.
    method_variables: Vec<Vec<JavaType>>,
    /// The variables around a class within a method that it uses, once they are known: their
    /// positions among those that are visible, and the number of the type for their copies.
    pub(crate) captured: RefCell<Option<(Vec<usize>, usize)>>,
    /// The field for the object of the class around it, if it is an inner class.
    pub(crate) outer_field: Option<FieldIndex>,
    /// The field for the copies of variables, if it is a class within a method.
    pub(crate) environment_field: Option<FieldIndex>,
    /// The types of the superclass, first, and the interfaces.
    pub(crate) supertypes: Vec<JavaType>,
    /// All superclasses and interfaces, direct or not.
    ancestors: Vec<u32>,
    /// How many fields objects have, including those of superclasses.
    pub(crate) member_count: u32,
    /// The name, including those of the classes around it. Classes of other packages than the
    /// first one of the program begin with their package, so names are unique.
    pub(crate) name: String,
    pub(crate) outer: Option<ClassIndex>,
    pub(crate) is_library: bool,
    /// Why no code can name the class. This only happens in dependencies.
    pub(crate) problem: Option<JavaError>,
    /// Why the class can be named, but no code of it can run.
    pub(crate) code_problem: Option<JavaError>,
    pub(crate) fields: Vec<Field<'a>>,
    pub(crate) methods: Vec<Method<'a>>,
    pub(crate) constructors: Vec<Method<'a>>,
    pub(crate) initializer: Option<Initializer>,
    /// The function that does so, once something requests it.
    initializer_function: Cell<Option<FunctionIndex>>,
}

/// How a class is initialized if that needs code.
#[derive(Clone, Copy)]
pub(crate) struct Initializer {
    /// The variable that keeps it from running twice.
    pub(crate) started: GlobalIndex,
    /// The variable for whether uses have to find out more: while it runs, and after it ended
    /// with an exception.
    pub(crate) unusual: GlobalIndex,
}

/// A lambda expression or method reference, which is compiled like a class with one method.
#[derive(Clone)]
pub(crate) struct LambdaClass {
    /// The class around it.
    pub(crate) class: ClassIndex,
    pub(crate) interface: ClassIndex,
    /// The method of the interface that it implements.
    pub(crate) method: (ClassIndex, usize),
    /// The types of the variables that it uses.
    pub(crate) fields: Vec<JavaType>,
    pub(crate) function: Option<FunctionIndex>,
    /// The name in stack traces.
    pub(crate) trace_name: String,
}

pub(crate) struct Classes<'a> {
    pub(crate) packages: Packages<'a>,
    pub(crate) list: Vec<Class<'a>>,
    /// The classes within others, by the one around them and their names.
    nested: HashMap<(ClassIndex, &'a str), ClassIndex>,
    library: HashMap<&'a str, ClassIndex>,
    pub(crate) globals: Vec<hir::Global>,
    /// The functions that choose between overriding methods.
    dispatchers: RefCell<HashMap<(ClassIndex, ClassIndex, usize), FunctionIndex>>,
    /// The types of the arrays that the program creates.
    pub(crate) arrays: RefCell<Vec<JavaType>>,
    pub(crate) lambdas: RefCell<Vec<LambdaClass>>,
    /// Whether the code so far creates objects of each class.
    created: RefCell<Vec<bool>>,
    /// The enums that class literals name.
    enums: RefCell<Vec<ClassIndex>>,
    /// Functions that were compiled along with the code around them.
    kept: RefCell<HashMap<usize, hir::Function>>,
    /// What to compile, in the order of the functions' indices.
    pub(crate) functions: RefCell<Vec<(ClassIndex, Code<'a>)>>,
    /// For each of them, the function that requested it and the call there.
    origins: RefCell<Vec<Option<(usize, Position)>>>,
    /// The function that is being compiled and the call in it.
    current: Cell<Option<(usize, Position)>>,
    /// The functions that code of the program itself calls, and one of the places.
    direct: RefCell<HashMap<usize, Position>>,
    /// The paths of the program's files.
    pub(crate) paths: Vec<String>,
    /// What is not supported in the libraries that the program uses.
    pub(crate) unsupported: RefCell<Vec<String>>,
    /// Whether the function that was compiled last can only fail.
    pub(crate) is_hopeless: Cell<bool>,
    /// The first thing in it that is not supported.
    pub(crate) failure: RefCell<Option<JavaError>>,
}

impl<'a> Classes<'a> {
    /// Collects all declarations and evaluates constants. Requests everything in the
    /// program; library methods are requested when they are called.
    pub(crate) fn new(program: &'a [ast::File], library: &'a ast::File) -> Result<Self, JavaError> {
        let mut classes = Self {
            packages: Packages::default(),
            list: Vec::new(),
            nested: HashMap::new(),
            library: HashMap::new(),
            globals: Vec::new(),
            dispatchers: RefCell::new(HashMap::new()),
            // The runtime creates these.
            arrays: RefCell::new(
                [JavaType::Char, JavaType::String]
                    .into_iter()
                    .filter_map(JavaType::array)
                    .collect(),
            ),
            lambdas: RefCell::new(Vec::new()),
            created: RefCell::new(Vec::new()),
            enums: RefCell::new(Vec::new()),
            kept: RefCell::new(HashMap::new()),
            functions: RefCell::new(Vec::new()),
            origins: RefCell::new(Vec::new()),
            current: Cell::new(None),
            direct: RefCell::new(HashMap::new()),
            paths: Vec::new(),
            unsupported: RefCell::new(Vec::new()),
            is_hopeless: Cell::new(false),
            failure: RefCell::new(None),
        };
        generics::reset();
        // `Object`, the first class of the library, must be the first of all.
        for source in &library.classes {
            let index = ClassIndex(classes.list.len());
            if classes.library.insert(&source.name, index).is_some() {
                return source
                    .position
                    .semantic(format!("class `{}` is already defined", source.name));
            }
            classes.add(source, "", None, true)?;
        }
        for file in program {
            let package = classes.packages.add_file(file);
            let prefix = classes.packages.prefix(package);
            for source in &file.classes {
                let index = ClassIndex(classes.list.len());
                classes.packages.add_class(source, package, index)?;
                classes.add(source, &prefix, None, false)?;
            }
        }
        for (number, file) in program.iter().enumerate() {
            classes.add_imports(number, file)?;
        }
        for file in program {
            classes.check_annotations(file)?;
        }
        for index in 0..classes.list.len() {
            let parameters = &classes.list[index].source.type_parameters;
            let variables = match classes.declare_variables(parameters, ClassIndex(index), &[]) {
                Err(problem) if classes.is_dependency(ClassIndex(index)) => {
                    classes.list[index].problem = Some(problem);
                    unbounded(parameters)
                }
                result => result?,
            };
            // Inner classes share the variables of the class around them.
            let class = &classes.list[index];
            let outer = class.outer.filter(|_| {
                class.source.is_inner && matches!(class.source.form, ast::ClassForm::Plain)
            });
            let outer = outer.map(|outer| classes.list[outer.0].parameters.clone());
            let variables = variables
                .into_iter()
                .chain(outer.into_iter().flatten())
                .collect();
            classes.list[index].parameters = variables;
        }
        for index in 0..classes.list.len() {
            let mut variables = Vec::new();
            for method in &classes.list[index].source.methods {
                let outer = classes.visible_variables(ClassIndex(index), method.is_static, &[]);
                let parameters = &method.type_parameters;
                let own = classes.declare_variables(parameters, ClassIndex(index), &outer);
                variables.push(match own {
                    // Reading the bounds again reports the problem, if the method is used.
                    Err(_) if classes.is_dependency(ClassIndex(index)) => unbounded(parameters),
                    result => result?,
                });
            }
            classes.list[index].method_variables = variables;
        }
        for index in 0..classes.list.len() {
            let class = &classes.list[index];
            let (parameters, variables) = (&class.source.type_parameters, &class.parameters);
            let result =
                classes.resolve_bounds(parameters, variables, ClassIndex(index), variables);
            match result {
                Err(problem) if classes.is_dependency(ClassIndex(index)) => {
                    classes.list[index].problem = Some(problem);
                }
                result => result?,
            }
        }
        // Names of supertypes can be those of classes that others inherit, so all must be known
        // before the names have their final meaning. Errors are reported then.
        let mut unknown = usize::MAX;
        loop {
            let count = (0..classes.list.len())
                .filter(|&index| classes.add_supertypes(ClassIndex(index)).is_err())
                .count();
            if count == 0 || count >= unknown {
                break;
            }
            unknown = count;
        }
        // A class cannot be used without its supertypes, and those that need it cannot either.
        loop {
            let mut has_problem = false;
            for index in 0..classes.list.len() {
                if classes.list[index].problem.is_some() {
                    let class = &mut classes.list[index];
                    class.superclass = Some(OBJECT_CLASS);
                    class.interfaces = Vec::new();
                    class.supertypes = vec![OBJECT];
                    continue;
                }
                match classes.add_supertypes(ClassIndex(index)) {
                    Err(problem) if classes.is_dependency(ClassIndex(index)) => {
                        classes.list[index].problem = Some(problem);
                        has_problem = true;
                    }
                    result => result?,
                }
            }
            if !has_problem {
                break;
            }
        }
        for index in 0..classes.list.len() {
            let mut ancestors = Vec::new();
            classes.collect_ancestors(ClassIndex(index), &mut ancestors)?;
            ancestors.sort_unstable();
            classes.list[index].ancestors = ancestors;
        }
        classes.check_sealed()?;
        for index in (0..classes.list.len()).map(ClassIndex) {
            if !classes.is_dependency(index) {
                classes.check_surrounding_classes(index)?;
            }
        }
        for class in &classes.list {
            generics::add_class(&class.parameters, &class.supertypes);
        }
        if let Some(comparable) = classes.in_library("Comparable") {
            let JavaType::Class(comparable) = classes.raw_type(comparable) else {
                return Ok(classes);
            };
            let arguments = types::intern_types(&[JavaType::String]);
            let comparable = JavaType::Class(ClassType {
                arguments,
                ..comparable
            });
            let mut supertypes = vec![OBJECT, comparable];
            if let Some(sequence) = classes.in_library("CharSequence") {
                supertypes.push(classes.raw_type(sequence));
            }
            generics::set_string_supertypes(&supertypes);
        }

        // Fields of superclasses come first, and those have fewer ancestors.
        let mut order: Vec<usize> = (0..classes.list.len()).collect();
        order.sort_by_key(|&index| classes.list[index].ancestors.len());
        for &index in &order {
            classes.add_members(ClassIndex(index))?;
        }
        for index in (0..classes.list.len()).map(ClassIndex) {
            if classes.is_dependency(index) {
                classes.list[index.0].code_problem = classes.check_overrides(index).err();
                continue;
            }
            classes.check_declared_types(index)?;
            classes.check_overrides(index)?;
        }
        // The class that a program starts with cannot do without its superclass.
        let first = program.first().and_then(|file| file.classes.first());
        let first = first.and_then(|first| {
            let mut classes = classes.list.iter();
            classes.find(|class| std::ptr::eq(class.source, first))
        });
        if let Some(problem) = first.and_then(|class| class.problem.as_ref()) {
            return Err(problem.clone());
        }
        *classes.created.borrow_mut() = vec![false; classes.list.len()];
        classes.note_created(OBJECT_CLASS);
        classes.evaluate_constants();
        classes.request_program();
        classes.allocate_globals();
        Ok(classes)
    }

    /// Checks that a class does not extend one within itself, and that there is an object around
    /// it if its superclass needs one.
    fn check_surrounding_classes(&self, class: ClassIndex) -> Result<(), JavaError> {
        let info = &self.list[class.0];
        let position = info.source.position;
        for &supertype in info.superclass.iter().chain(&info.interfaces) {
            let mut around = self.list[supertype.0].outer;
            while let Some(outer) = around {
                if outer == class {
                    return position.semantic(format!(
                        "class `{}` extends a class within itself",
                        info.source.simple_name
                    ));
                }
                around = self.list[outer.0].outer;
            }
        }
        let superclass = info.superclass.map(|class| &self.list[class.0]);
        let Some(needed) = superclass
            .filter(|superclass| superclass.source.is_inner)
            .and_then(|superclass| superclass.outer)
        else {
            return Ok(());
        };
        let mut current = info;
        while current.source.is_inner
            && let Some(outer) = current.outer
        {
            if self.is_subclass(outer, needed) {
                return Ok(());
            }
            current = &self.list[outer.0];
        }
        position.semantic(format!(
            "the superclass of `{}` needs an object of `{}`, but there is none here",
            info.name, self.list[needed.0].name
        ))
    }

    /// Adds a class and those nested in it, without their members.
    fn add(
        &mut self,
        source: &'a ast::Class,
        prefix: &str,
        outer: Option<ClassIndex>,
        is_library: bool,
    ) -> Result<(), JavaError> {
        let mut name = format!("{prefix}{}", source.name);
        let mut surrounding = outer;
        while let Some(index) = surrounding {
            let class = &self.list[index.0];
            if class.source.simple_name == source.simple_name && !source.simple_name.is_empty() {
                return source.position.semantic(format!(
                    "class `{}` has the name of a class around it",
                    source.simple_name
                ));
            }
            surrounding = class.outer;
        }
        if let Some(outer) = outer {
            name = format!("{}.{name}", self.list[outer.0].name);
        }
        let index = ClassIndex(self.list.len());
        self.list.push(Class {
            source,
            name,
            outer,
            is_library,
            problem: None,
            code_problem: None,
            fields: Vec::new(),
            methods: Vec::new(),
            constructors: Vec::new(),
            superclass: None,
            interfaces: Vec::new(),
            parameters: Vec::new(),
            method_variables: Vec::new(),
            captured: RefCell::new(None),
            outer_field: None,
            environment_field: None,
            supertypes: Vec::new(),
            ancestors: Vec::new(),
            member_count: 0,
            initializer: None,
            initializer_function: Cell::new(None),
        });
        for nested in &source.nested {
            // `add` gives the next position to the class.
            let position = ClassIndex(self.list.len());
            let key = (index, &*nested.name);
            if self.nested.insert(key, position).is_some() {
                return nested
                    .position
                    .semantic(format!("class `{}` is already defined", nested.name));
            }
            self.add(nested, "", Some(index), is_library)?;
        }
        Ok(())
    }

    /// Creates the type variables that a class or method declares, without their bounds.
    fn declare_variables(
        &self,
        parameters: &[ast::TypeParameter],
        from: ClassIndex,
        outer: &[JavaType],
    ) -> Result<Vec<JavaType>, JavaError> {
        let mut variables: Vec<JavaType> = Vec::new();
        for parameter in parameters {
            if parameters
                .iter()
                .take(variables.len())
                .any(|other| other.name == parameter.name)
            {
                return parameter.position.semantic(format!(
                    "type variable `{}` is already defined",
                    parameter.name
                ));
            }
            let erasure = match parameter.bounds.first() {
                None => OBJECT,
                Some(bound) => {
                    let bound = ast::TypeName {
                        arguments: None,
                        ..bound.clone()
                    };
                    let known: Vec<_> = variables.iter().chain(outer).copied().collect();
                    self.resolve(&bound, from, &known)?.erased()
                }
            };
            if !erasure.is_reference() {
                return parameter
                    .position
                    .semantic(format!("`{erasure}` cannot be a bound"));
            }
            let id = generics::new_variable();
            let variable = VariableType::new(id, &parameter.name, erasure);
            variables.push(JavaType::Variable(variable));
        }
        Ok(variables)
    }

    /// Finds the bounds of type variables, which can refer to all that are visible.
    fn resolve_bounds(
        &self,
        parameters: &[ast::TypeParameter],
        variables: &[JavaType],
        from: ClassIndex,
        visible: &[JavaType],
    ) -> Result<(), JavaError> {
        for (parameter, variable) in parameters.iter().zip(variables) {
            let bounds: Result<Vec<_>, _> = parameter
                .bounds
                .iter()
                .map(|bound| self.resolve(bound, from, visible))
                .collect();
            if let JavaType::Variable(variable) = variable {
                generics::set_bounds(variable.id, &bounds?);
            }
        }
        Ok(())
    }

    /// The type variables that code of a class can use, given those of the method.
    pub(crate) fn visible_variables(
        &self,
        class: ClassIndex,
        is_static: bool,
        own: &[JavaType],
    ) -> Vec<JavaType> {
        let info = &self.list[class.0];
        let mut visible = own.to_vec();
        if !is_static {
            visible.extend(&info.parameters);
        }
        if let (
            ast::ClassForm::Anonymous { method, is_static }
            | ast::ClassForm::Local { method, is_static },
            Some(outer),
        ) = (&info.source.form, info.outer)
        {
            let variables = method.and_then(|index| self.list[outer.0].method_variables.get(index));
            let own = variables.map_or(&[][..], |variables| variables);
            visible.extend(self.visible_variables(outer, *is_static, own));
        }
        visible
    }

    /// The type variables that the code of a method can use.
    pub(crate) fn variables_of(&self, class: ClassIndex, method: &ast::Method) -> Vec<JavaType> {
        let info = &self.list[class.0];
        let mut sources = info.source.methods.iter();
        let index = sources.position(|other| std::ptr::eq(other, method));
        let own = index.map_or(&[][..], |index| &info.methods[index].variables);
        self.visible_variables(class, method.is_static, own)
    }

    /// Finds the classes that a class extends and implements.
    fn add_supertypes(&mut self, index: ClassIndex) -> Result<(), JavaError> {
        let source = self.list[index.0].source;
        let find = |name: &ast::TypeName| match &name.base {
            ast::BaseType::Basic(ty) => name.position.semantic(format!("cannot extend `{ty}`")),
            ast::BaseType::Compiled(class) => self.compiled_class(class, name.position),
            ast::BaseType::Class(path) => match self.find_path(path, index) {
                Some((class, count)) if count == path.len() => Ok(class),
                _ => self.unknown_class(name.position, path, index),
            },
        };
        let mut superclass = match source.form {
            ast::ClassForm::Plain | ast::ClassForm::Local { .. } => {
                (index.0 != 0).then_some(OBJECT_CLASS)
            }
            ast::ClassForm::Enum => self.in_library("Enum"),
            ast::ClassForm::Record(_) => self.in_library("Record"),
            ast::ClassForm::ConstantBody => self.list[index.0].outer,
            ast::ClassForm::Anonymous { .. } => Some(OBJECT_CLASS),
        };
        if let (Some(name), true) = (&source.superclass, source.is_anonymous()) {
            if name.arguments.as_ref().is_some_and(Vec::is_empty) {
                return name.position.unsupported("anonymous classes with `<>`");
            }
            let class = find(name)?;
            if self.list[class.0].source.is_interface {
                let variables = self.visible_variables(index, false, &[]);
                let supertypes = vec![OBJECT, self.resolve(name, index, &variables)?];
                let class_info = &mut self.list[index.0];
                class_info.superclass = superclass;
                class_info.interfaces = vec![class];
                class_info.supertypes = supertypes;
                return Ok(());
            }
        }
        if let Some(name) = &source.superclass {
            let class = find(name)?;
            let info = self.list[class.0].source;
            let is_implicit = [self.in_library("Enum"), self.in_library("Record")];
            // The compiler that created bytecode has checked the rest.
            let is_compiled = matches!(name.base, ast::BaseType::Compiled(_));
            if info.is_interface
                || info.is_final
                || !is_compiled && (info.is_enum() || is_implicit.contains(&Some(class)))
            {
                return name.position.semantic(format!(
                    "`{}` is not a class that can be extended",
                    info.name
                ));
            }
            superclass = Some(class);
        }
        let mut interfaces = Vec::new();
        for name in &source.interfaces {
            let class = find(name)?;
            if !self.list[class.0].source.is_interface {
                let name_text = &self.list[class.0].source.name;
                return name
                    .position
                    .semantic(format!("`{name_text}` is not an interface"));
            }
            interfaces.push(class);
        }
        let variables = &self.visible_variables(index, false, &[]);
        let mut supertypes = Vec::new();
        match (&source.superclass, superclass) {
            (Some(name), _) => supertypes.push(self.resolve(name, index, variables)?),
            (None, Some(class)) if source.is_enum() => {
                if let JavaType::Class(superclass) = self.raw_type(class) {
                    supertypes.push(JavaType::Class(ClassType {
                        arguments: types::intern_types(&[self.raw_type(index)]),
                        ..superclass
                    }));
                }
            }
            (None, Some(class)) => supertypes.push(self.raw_type(class)),
            (None, None) => {}
        }
        for name in &source.interfaces {
            supertypes.push(self.resolve(name, index, variables)?);
        }
        let class = &mut self.list[index.0];
        class.superclass = superclass;
        class.interfaces = interfaces;
        class.supertypes = supertypes;
        Ok(())
    }

    /// The classes that may extend a sealed one directly.
    pub(crate) fn permitted(&self, class: ClassIndex) -> Vec<ClassIndex> {
        let source = self.list[class.0].source;
        if !source.permits.is_empty() {
            let names = source.permits.iter();
            return names
                .filter_map(|name| self.permitted_class(name, class).ok())
                .collect();
        }
        let extends = |other: &Class<'_>| {
            other.source.position.file == source.position.file
                && (other.superclass == Some(class) || other.interfaces.contains(&class))
        };
        let classes = self.list.iter().enumerate();
        classes
            .filter(|(_, other)| extends(other))
            .map(|(index, _)| ClassIndex(index))
            .collect()
    }

    fn permitted_class(
        &self,
        name: &ast::TypeName,
        from: ClassIndex,
    ) -> Result<ClassIndex, JavaError> {
        match &name.base {
            ast::BaseType::Class(path) => match self.find_path(path, from) {
                Some((class, count)) if count == path.len() => Ok(class),
                _ => self.unknown_class(name.position, path, from),
            },
            ast::BaseType::Compiled(class) => self.compiled_class(class, name.position),
            ast::BaseType::Basic(ty) => name
                .position
                .semantic(format!("`{ty}` cannot extend a class")),
        }
    }

    /// Checks that sealed classes and those that extend them agree. The authors of libraries
    /// compiled them already.
    fn check_sealed(&self) -> Result<(), JavaError> {
        for index in (0..self.list.len()).map(ClassIndex) {
            let class = &self.list[index.0];
            let source = class.source;
            if class.is_library || self.is_dependency(index) {
                continue;
            }
            if source.is_sealed {
                for name in &source.permits {
                    let permitted = &self.list[self.permitted_class(name, index)?.0];
                    if permitted.superclass != Some(index) && !permitted.interfaces.contains(&index)
                    {
                        return name.position.semantic(format!(
                            "class `{}` must extend `{}` directly",
                            permitted.source.simple_name, source.simple_name
                        ));
                    }
                }
                if self.permitted(index).is_empty() {
                    return source.position.semantic(format!(
                        "no class extends the sealed class `{}`",
                        source.simple_name
                    ));
                }
            }
            let mut supertypes = class.superclass.iter().chain(&class.interfaces);
            let sealed = supertypes.find(|other| self.list[other.0].source.is_sealed);
            let Some(&sealed) = sealed else {
                if source.is_open {
                    return source
                        .position
                        .semantic("a class that is `non-sealed` must extend a sealed one");
                }
                continue;
            };
            let name = &self.list[sealed.0].source.simple_name;
            // The constants of a sealed enum do not exist, and those of others are part of it.
            if source.is_in_method() || !self.permitted(sealed).contains(&index) {
                return source.position.semantic(format!(
                    "this class is not allowed to extend the sealed class `{name}`"
                ));
            }
            if !(source.is_final || source.is_enum() || source.is_sealed || source.is_open) {
                return source.position.semantic(format!(
                    "a class that extends the sealed class `{name}` must be `final`, `sealed` or \
                     `non-sealed`"
                ));
            }
        }
        Ok(())
    }

    fn collect_ancestors(
        &self,
        index: ClassIndex,
        ancestors: &mut Vec<u32>,
    ) -> Result<(), JavaError> {
        let mut pending = vec![index];
        while let Some(current) = pending.pop() {
            let class = &self.list[current.0];
            for &supertype in class.superclass.iter().chain(&class.interfaces) {
                if supertype == index {
                    let source = self.list[index.0].source;
                    return source
                        .position
                        .semantic(format!("class `{}` extends itself", source.simple_name));
                }
                let number = u32::try_from(supertype.0).unwrap_or(u32::MAX);
                if !ancestors.contains(&number) {
                    ancestors.push(number);
                    pending.push(supertype);
                }
            }
        }
        Ok(())
    }

    /// Whether a class is another one or extends or implements it.
    pub(crate) fn is_subclass(&self, class: ClassIndex, other: ClassIndex) -> bool {
        let is_other = |&ancestor: &u32| ancestor as usize == other.0;
        class == other || self.list[class.0].ancestors.iter().any(is_other)
    }

    fn add_members(&mut self, index: ClassIndex) -> Result<(), JavaError> {
        let source = self.list[index.0].source;
        let is_library = self.list[index.0].is_library;
        let mut fields: Vec<Field<'a>> = Vec::new();
        let superclass = self.list[index.0].superclass;
        let mut members = superclass.map_or(0, |class| self.list[class.0].member_count);
        let mut hidden_field = |is_needed: bool| {
            let field = is_needed.then(|| FieldIndex::from_raw(members));
            members += u32::from(is_needed);
            field
        };
        let outer_field = hidden_field(source.is_inner);
        let environment_field = hidden_field(source.is_in_method());
        for field in &source.fields {
            if fields.iter().any(|other| other.source.name == field.name) {
                return field
                    .position
                    .semantic(format!("field `{}` is already defined", field.name));
            }
            let member = (!field.is_static).then(|| FieldIndex::from_raw(members));
            members += u32::from(member.is_some());
            let visible = self.visible_variables(index, field.is_static, &[]);
            let ty = self.resolve(&field.ty, index, &visible);
            let (ty, problem) = self.or_unknown(index, ty)?;
            fields.push(Field {
                source: field,
                ty,
                problem,
                constant: None,
                initial: None,
                global: None,
                member,
            });
        }

        let mut methods: Vec<Method<'a>> = Vec::new();
        for (position, method) in source.methods.iter().enumerate() {
            let target = if method.body.is_some() {
                Target::Function(Cell::new(None))
            } else {
                match (&*method.name, native(&method.name)) {
                    _ if method.is_abstract => Target::Function(Cell::new(None)),
                    ("units", _) => Target::Intrinsic(Intrinsic::Units),
                    ("unit", _) => Target::Intrinsic(Intrinsic::Unit),
                    ("type_name" | "describe" | "check_store" | "enum_constants", _) => {
                        Target::Function(Cell::new(None))
                    }
                    (_, Some(function)) => Target::Runtime(function),
                    _ => return method.position.unsupported("this native method"),
                }
            };
            if method.is_abstract && !source.is_abstract {
                return method.position.semantic(format!(
                    "class `{}` must be abstract because of the method `{}`",
                    source.name, method.name
                ));
            }
            let code = if method.body.is_none() && method.name == "type_name" && is_library {
                Code::TypeName
            } else if method.body.is_none() && method.name == "describe" && is_library {
                Code::Describe
            } else if method.body.is_none() && method.name == "check_store" && is_library {
                Code::CheckStore
            } else if method.body.is_none() && method.name == "enum_constants" && is_library {
                Code::EnumConstants
            } else {
                Code::Method(method)
            };
            let variables = self.list[index.0].method_variables[position].clone();
            let visible = self.visible_variables(index, method.is_static, &variables);
            let bounds = self.resolve_bounds(&method.type_parameters, &variables, index, &visible);
            let mut problem = self.or_problem(index, bounds)?.err();
            let result = match &method.result {
                Some(result) => {
                    let ty = self.resolve(result, index, &visible);
                    let (ty, unknown) = self.or_unknown(index, ty)?;
                    problem = problem.or(unknown);
                    Some(ty)
                }
                None => None,
            };
            let parameters =
                self.known_parameters(&method.parameters, index, &visible, &mut problem)?;
            let throws = self.resolve_exceptions(&method.throws, index, &visible);
            let throws = match self.or_problem(index, throws)? {
                Ok(throws) => throws,
                Err(unknown) => {
                    problem = problem.or(Some(unknown));
                    Vec::new()
                }
            };
            let is_new = problem.is_none();
            methods.push(Method {
                name: &method.name,
                variables,
                parameters,
                result,
                problem,
                access: method.access,
                is_static: method.is_static,
                is_abstract: method.is_abstract,
                is_final: method.is_final,
                is_variable: method
                    .parameters
                    .iter()
                    .any(|parameter| parameter.is_variable),
                throws,
                code,
                target,
            });
            if is_new {
                require_new(&methods, method.position)?;
            }
        }

        let mut constructors: Vec<Method<'a>> = Vec::new();
        for constructor in &source.constructors {
            constructors.push(self.constructor(index, constructor)?);
            if constructors.last().is_some_and(|new| new.problem.is_none()) {
                require_new(&constructors, constructor.position)?;
            }
        }
        if let Some(record) = source.record() {
            check_accessors(record, &fields, &methods, source)?;
            let implicit = self.constructor(index, &record.constructor)?;
            let is_canonical = |other: &Method<'_>| other.parameters == implicit.parameters;
            match constructors.iter().position(is_canonical) {
                Some(canonical) => check_names(record, &source.constructors[canonical])?,
                None => constructors.push(implicit),
            }
        }
        if constructors.is_empty() {
            constructors.push(Method {
                name: &source.name,
                variables: Vec::new(),
                parameters: Vec::new(),
                result: None,
                access: source.access,
                is_static: false,
                is_abstract: false,
                is_final: false,
                is_variable: false,
                throws: Vec::new(),
                problem: None,
                code: Code::Constructor(None),
                target: Target::Function(Cell::new(None)),
            });
        }
        let class = &mut self.list[index.0];
        class.member_count = members;
        class.outer_field = outer_field;
        class.environment_field = environment_field;
        class.fields = fields;
        class.methods = methods;
        class.constructors = constructors;
        Ok(())
    }

    fn constructor(
        &self,
        class: ClassIndex,
        source: &'a ast::Constructor,
    ) -> Result<Method<'a>, JavaError> {
        let visible = &self.list[class.0].parameters;
        let mut problem = None;
        let parameters = self.known_parameters(&source.parameters, class, visible, &mut problem)?;
        let throws = self.resolve_exceptions(&source.throws, class, visible);
        let throws = match self.or_problem(class, throws)? {
            Ok(throws) => throws,
            Err(unknown) => {
                problem = problem.or(Some(unknown));
                Vec::new()
            }
        };
        Ok(Method {
            name: &self.list[class.0].source.name,
            variables: Vec::new(),
            parameters,
            result: None,
            problem,
            access: source.access,
            is_static: false,
            is_abstract: false,
            is_final: false,
            is_variable: source
                .parameters
                .iter()
                .any(|parameter| parameter.is_variable),
            throws,
            code: Code::Constructor(Some(source)),
            target: Target::Function(Cell::new(None)),
        })
    }

    /// Finds the classes in a `throws` clause.
    pub(crate) fn resolve_exceptions(
        &self,
        names: &[ast::TypeName],
        from: ClassIndex,
        variables: &[JavaType],
    ) -> Result<Vec<JavaType>, JavaError> {
        let resolve = |name| match self.resolve(name, from, variables)? {
            ty if ty.widens_to(self.throwable()) => Ok(ty),
            ty => name
                .position
                .semantic(format!("`{ty}` is not an exception")),
        };
        names.iter().map(resolve).collect()
    }

    /// The type of all exceptions.
    pub(crate) fn throwable(&self) -> JavaType {
        self.in_library("Throwable")
            .map_or(JavaType::Null, |class| self.class_type(class))
    }

    pub(crate) fn is_exception(&self, class: ClassIndex) -> bool {
        self.in_library("Throwable")
            .is_some_and(|throwable| self.is_subclass(class, throwable))
    }

    /// Whether methods have to declare an exception that they throw.
    /// The class of an exception that must be caught or declared. For a type variable, that is
    /// its bound.
    pub(crate) fn checked_exception(&self, ty: JavaType) -> Option<ClassIndex> {
        let JavaType::Class(class) = ty.erased() else {
            return None;
        };
        let class = ClassIndex(class.index as usize);
        self.is_checked_exception(class).then_some(class)
    }

    pub(crate) fn is_checked_exception(&self, class: ClassIndex) -> bool {
        let is_kind = |name| {
            let kind = self.in_library(name);
            kind.is_some_and(|kind| self.is_subclass(class, kind))
        };
        is_kind("Throwable") && !is_kind("RuntimeException") && !is_kind("Error")
    }

    /// The types of parameters. In a dependency, those that are not known set the problem.
    fn known_parameters(
        &self,
        parameters: &[ast::Parameter],
        from: ClassIndex,
        variables: &[JavaType],
        problem: &mut Option<JavaError>,
    ) -> Result<Vec<JavaType>, JavaError> {
        let mut types = Vec::new();
        for parameter in parameters {
            let ty = self.resolve(&parameter.ty, from, variables);
            let (ty, unknown) = self.or_unknown(from, ty)?;
            *problem = problem.take().or(unknown);
            types.push(ty);
        }
        Ok(types)
    }

    /// Whether a class belongs to a library that the program uses. Only what the program needs of
    /// it has to be supported.
    pub(crate) fn is_dependency(&self, class: ClassIndex) -> bool {
        let class = &self.list[class.0];
        !class.is_library && self.packages.is_dependency(class.source.position.file)
    }

    /// Whether something unsupported in the code of a class only matters when it runs. That is so
    /// for libraries, but not for the class that a program starts with, even if it is compiled.
    pub(crate) fn is_tolerant(&self, class: ClassIndex) -> bool {
        self.is_dependency(class) && self.list[class.0].source.position.file != 0
    }

    /// Finds a class by its name in bytecode.
    fn compiled_class(&self, name: &str, position: Position) -> Result<ClassIndex, JavaError> {
        let (package, class) = name.rsplit_once('/').unwrap_or(("", name));
        if name.starts_with("java/") {
            let mut names = class.split('$');
            let path = package.split('/').chain(names.next());
            let path: Vec<_> = path.map(str::to_owned).collect();
            let found = self.find_in_library(&path);
            let found = found.filter(|&(_, count)| count == path.len());
            let nested = found.and_then(|(class, _)| {
                names.try_fold(class, |class, name| self.find_nested(class, name))
            });
            return match nested {
                Some(class) => Ok(class),
                None => position.unsupported(format!("the class `{}`", name.replace('/', "."))),
            };
        }
        self.packages
            .compiled_class(&package.replace('/', "."), class, position)
    }

    /// Allows an error in a dependency for now.
    fn or_problem<T>(
        &self,
        class: ClassIndex,
        result: Result<T, JavaError>,
    ) -> Result<Result<T, JavaError>, JavaError> {
        match result {
            Err(error) if !self.is_dependency(class) => Err(error),
            result => Ok(result),
        }
    }

    /// Replaces the type of a member of a dependency that is not known by one that nothing else
    /// has.
    fn or_unknown(
        &self,
        class: ClassIndex,
        ty: Result<JavaType, JavaError>,
    ) -> Result<(JavaType, Option<JavaError>), JavaError> {
        Ok(match self.or_problem(class, ty)? {
            Ok(ty) => (ty, None),
            Err(problem) => {
                let unknown = self.in_library("$Unknown");
                (
                    unknown.map_or(OBJECT, |unknown| self.raw_type(unknown)),
                    Some(problem),
                )
            }
        })
    }

    /// Finds the type that a name in class `from` refers to, given the type variables that
    /// can be used there.
    pub(crate) fn resolve(
        &self,
        name: &ast::TypeName,
        from: ClassIndex,
        variables: &[JavaType],
    ) -> Result<JavaType, JavaError> {
        let position = name.position;
        let is_named = |ty: &&JavaType| {
            matches!((ty, &name.base), (JavaType::Variable(variable), ast::BaseType::Class(path))
                if *path == [variable.name])
        };
        let variable = variables.iter().find(is_named);
        let mut ty = match (&name.base, variable) {
            (_, Some(variable)) => *variable,
            (ast::BaseType::Class(_), None)
                if self.list[from.0].parameters.iter().any(|ty| is_named(&ty)) =>
            {
                return position
                    .semantic("a static member cannot use the type variables of its class");
            }
            (ast::BaseType::Basic(ty), None) => *ty,
            (ast::BaseType::Compiled(class), None) => {
                self.raw_type(self.compiled_class(class, position)?)
            }
            (ast::BaseType::Class(path), None) => match self.find_path(path, from) {
                Some((class, count)) if count == path.len() => {
                    self.with_arguments(name, class, from, variables)?
                }
                _ => return self.unknown_class(position, path, from),
            },
        };
        if name.arguments.is_some() && !matches!(ty, JavaType::Class(_)) {
            return position.semantic(format!("`{ty}` does not take type arguments"));
        }
        for _ in 0..name.dimensions {
            ty = match ty.array() {
                Some(array) => array,
                None => {
                    return name
                        .position
                        .unsupported("arrays with this many dimensions");
                }
            };
        }
        Ok(ty)
    }

    fn unknown_class<T>(
        &self,
        position: Position,
        path: &[String],
        from: ClassIndex,
    ) -> Result<T, JavaError> {
        self.explain(position, path, from)?;
        position.unsupported(format!("the class `{}`", path.join(".")))
    }

    /// The type of a class with the type arguments that a name has.
    fn with_arguments(
        &self,
        name: &ast::TypeName,
        class: ClassIndex,
        from: ClassIndex,
        variables: &[JavaType],
    ) -> Result<JavaType, JavaError> {
        let ty = self.raw_type(class);
        let count = self.list[class.0].source.type_parameters.len();
        // An inner class also needs the type arguments of the class around it.
        let outer_arguments =
            if let (Some(outer_name), Some(outer)) = (&name.outer, self.list[class.0].outer) {
                let own = Some(Vec::new());
                match self.with_own_arguments(outer_name, outer, from, variables, own)? {
                    JavaType::Class(outer) if self.list[class.0].source.is_inner => {
                        Some(outer.arguments.to_vec())
                    }
                    _ => {
                        return name
                            .position
                            .semantic("this class does not depend on type arguments of another");
                    }
                }
            } else if self.list[class.0].parameters.len() > count {
                self.outer_arguments(class, from, variables)
            } else {
                Some(Vec::new())
            };
        let (None, JavaType::Class(raw)) = (&name.arguments, ty) else {
            return self.with_own_arguments(name, class, from, variables, outer_arguments);
        };
        Ok(match outer_arguments {
            Some(arguments) if count == 0 => JavaType::Class(ClassType {
                arguments: types::intern_types(&arguments),
                ..raw
            }),
            _ => ty,
        })
    }

    /// The type arguments that the class around an inner class has for code in class `from`.
    fn outer_arguments(
        &self,
        class: ClassIndex,
        from: ClassIndex,
        variables: &[JavaType],
    ) -> Option<Vec<JavaType>> {
        let outer = self.list[class.0].outer?;
        let mut surrounding = Some(from);
        while let Some(current) = surrounding {
            if current == outer {
                let parameters = &self.list[outer.0].parameters;
                let is_visible = |ty| variables.contains(ty);
                return parameters
                    .iter()
                    .all(is_visible)
                    .then(|| parameters.clone());
            }
            let number = u32::try_from(outer.0).ok()?;
            if self.is_subclass(current, outer)
                && let Some(found) = self.class_type(current).as_super(number)
            {
                return (!found.arguments.is_empty()).then(|| found.arguments.to_vec());
            }
            surrounding = self.list[current.0].outer;
        }
        None
    }

    fn with_own_arguments(
        &self,
        name: &ast::TypeName,
        class: ClassIndex,
        from: ClassIndex,
        variables: &[JavaType],
        outer_arguments: Option<Vec<JavaType>>,
    ) -> Result<JavaType, JavaError> {
        let ty = self.raw_type(class);
        let (Some(names), JavaType::Class(raw)) = (&name.arguments, ty) else {
            return Ok(ty);
        };
        let count = self.list[class.0].source.type_parameters.len();
        if names.len() != count {
            return name.position.semantic(if count == 0 {
                format!("`{ty}` does not take type arguments")
            } else {
                format!("`{ty}` needs {count} type arguments")
            });
        }
        let mut arguments = Vec::new();
        for argument in names {
            let (name, wildcard) = match argument {
                ast::TypeArgument::Any => {
                    arguments.push(JavaType::any());
                    continue;
                }
                ast::TypeArgument::Type(name) => (name, None),
                ast::TypeArgument::Extends(name) => (name, Some(false)),
                ast::TypeArgument::Super(name) => (name, Some(true)),
            };
            let ty = self.resolve(name, from, variables)?;
            if !ty.is_reference() {
                return name
                    .position
                    .semantic(format!("`{ty}` cannot be a type argument"));
            }
            arguments.push(match wildcard {
                Some(is_super) => JavaType::wildcard(ty, is_super),
                None => ty,
            });
        }
        let Some(outer_arguments) = outer_arguments else {
            return Ok(ty);
        };
        arguments.extend(outer_arguments);
        Ok(JavaType::Class(ClassType {
            arguments: types::intern_types(&arguments),
            ..raw
        }))
    }

    /// The type of a class for code within it, where its type variables are the arguments.
    pub(crate) fn class_type(&self, class: ClassIndex) -> JavaType {
        self.type_with(class, &self.list[class.0].parameters)
    }

    /// The type of a class without type arguments.
    pub(crate) fn raw_type(&self, class: ClassIndex) -> JavaType {
        self.type_with(class, &[])
    }

    fn type_with(&self, class: ClassIndex, arguments: &[JavaType]) -> JavaType {
        let index = u32::try_from(class.0).unwrap_or(u32::MAX);
        let info = &self.list[class.0];
        let is_final = info.source.is_final;
        let is_interface = info.source.is_interface;
        let ty = ClassType::new(index, &info.name, arguments, is_interface, is_final);
        JavaType::Class(ty)
    }

    /// Describes the objects of all classes.
    pub(crate) fn heap_types(&self) -> Vec<HeapType> {
        let lambdas = self.lambdas.borrow();
        let lambdas = lambdas.iter().enumerate().filter_map(|(number, lambda)| {
            let JavaType::Class(ty) = self.lambda_type(number) else {
                return None;
            };
            let fields = lambda.fields.iter().enumerate();
            let fields = fields.map(|(index, ty)| neon_nir::Field {
                name: format!("captured{index}"),
                ty: ty.nir(),
            });
            let mut supertypes = vec![OBJECT, self.raw_type(lambda.interface)];
            supertypes.dedup();
            Some((ty, HeapTypeKind::Object(fields.collect()), supertypes))
        });
        types::heap_types(
            self.list
                .iter()
                .enumerate()
                .filter_map(|(index, class)| {
                    let JavaType::Class(ty) = self.raw_type(ClassIndex(index)) else {
                        return None;
                    };
                    let kind = if class.source.is_interface {
                        HeapTypeKind::Opaque
                    } else {
                        HeapTypeKind::Object(self.members(ClassIndex(index)))
                    };
                    let supertypes = class.superclass.iter().chain(&class.interfaces);
                    let supertypes = supertypes.map(|&class| self.raw_type(class));
                    Some((ty, kind, supertypes.collect()))
                })
                .chain(lambdas),
        )
    }

    // Functions

    /// Creates a number for a lambda expression.
    pub(crate) fn new_lambda(&self, class: ClassIndex, interface: ClassIndex) -> usize {
        let mut lambdas = self.lambdas.borrow_mut();
        lambdas.push(LambdaClass {
            class,
            interface,
            method: (interface, 0),
            fields: Vec::new(),
            function: None,
            trace_name: String::new(),
        });
        lambdas.len() - 1
    }

    pub(crate) fn finish_lambda(&self, number: usize, lambda: LambdaClass) {
        self.lambdas.borrow_mut()[number] = lambda;
    }

    /// The type of a lambda expression's object. These types follow those of the classes.
    pub(crate) fn lambda_type(&self, number: usize) -> JavaType {
        let index = u32::try_from(self.list.len() + number).unwrap_or(u32::MAX);
        JavaType::Class(ClassType::new(
            index,
            &format!("$$Lambda{number}"),
            &[],
            false,
            true,
        ))
    }

    /// Keeps the code of a function that something else requests.
    pub(crate) fn keep(&self, function: FunctionIndex, code: hir::Function) {
        self.kept.borrow_mut().insert(function.0, code);
    }

    pub(crate) fn take_kept(&self, function: usize) -> Option<hir::Function> {
        self.kept.borrow_mut().remove(&function)
    }

    /// The function for a method of a class, unless it is abstract.
    pub(crate) fn method_function(
        &self,
        class: ClassIndex,
        source: &ast::Method,
    ) -> Option<FunctionIndex> {
        let info = &self.list[class.0];
        let mut sources = info.source.methods.iter();
        let index = sources.position(|other| std::ptr::eq(other, source))?;
        match self.callee(class, &info.methods[index]) {
            Callee::Function(function) if !info.methods[index].is_abstract => Some(function),
            _ => None,
        }
    }

    /// The function for one of the constructors of a class.
    pub(crate) fn constructor_function(&self, class: ClassIndex, index: usize) -> FunctionIndex {
        match self.callee(class, &self.list[class.0].constructors[index]) {
            Callee::Function(function) => function,
            _ => self.request(class, Code::Constructor(None)),
        }
    }

    /// Finds the only abstract method of an interface, not counting those that `Object` has.
    pub(crate) fn functional_method(&self, interface: ClassIndex) -> Option<(ClassIndex, usize)> {
        let info = &self.list[interface.0];
        if !info.source.is_interface {
            return None;
        }
        let ancestors = info
            .ancestors
            .iter()
            .map(|&ancestor| ClassIndex(ancestor as usize));
        let mut found: Option<(ClassIndex, usize)> = None;
        for class in [interface].into_iter().chain(ancestors) {
            for (index, method) in self.list[class.0].methods.iter().enumerate() {
                if !method.is_abstract {
                    continue;
                }
                let method = self.overriding(interface, (class, index))?;
                let is_new = found != Some(method);
                if !self.method(method).is_abstract || self.object_method(method).is_some() {
                    continue;
                }
                if is_new && found.replace(method).is_some() {
                    return None;
                }
            }
        }
        found
    }

    /// Finds the method that a class has instead of one that it inherits, which can still be
    /// abstract.
    pub(crate) fn overriding(
        &self,
        class: ClassIndex,
        method: (ClassIndex, usize),
    ) -> Option<(ClassIndex, usize)> {
        let signature = self.signature(class, method);
        let mut candidates = self.methods(class, self.method(method).name).into_iter();
        candidates.find(|&candidate| self.signature(class, candidate) == signature)
    }

    /// Finds the method of `Object` with the same name and parameters.
    pub(crate) fn object_method(&self, method: (ClassIndex, usize)) -> Option<(ClassIndex, usize)> {
        let info = self.method(method);
        let mut methods = self.list[OBJECT_CLASS.0].methods.iter();
        let index = methods
            .position(|other| other.name == info.name && other.parameters == info.parameters)?;
        Some((OBJECT_CLASS, index))
    }

    /// Lists the fields of a class's objects, starting with those of superclasses.
    fn members(&self, class: ClassIndex) -> Vec<neon_nir::Field> {
        let mut chain = Vec::new();
        let mut current = Some(class);
        while let Some(class) = current {
            chain.push(class);
            current = self.list[class.0].superclass;
        }
        let mut members = Vec::new();
        for class in chain.into_iter().rev() {
            let info = &self.list[class.0];
            if let (Some(field), Some(outer)) = (info.outer_field, info.outer) {
                members.push(neon_nir::Field {
                    name: format!("outer.{}", field.as_u32()),
                    ty: self.raw_type(outer).nir(),
                });
            }
            if let Some(field) = info.environment_field {
                members.push(neon_nir::Field {
                    name: format!("environment.{}", field.as_u32()),
                    ty: OBJECT.nir(),
                });
            }
            for field in &self.list[class.0].fields {
                let Some(position) = field.member else {
                    continue;
                };
                // A class can hide a field of a superclass behind one of the same name.
                let name = &field.source.name;
                let is_hidden = members.iter().any(|m: &neon_nir::Field| m.name == *name);
                members.push(neon_nir::Field {
                    name: if is_hidden {
                        format!("{name}.{}", position.as_u32())
                    } else {
                        name.clone()
                    },
                    ty: field.ty.nir(),
                });
            }
        }
        members
    }

    // Inheritance

    /// Finds the methods of a name that a class has or inherits, with the classes that
    /// declare them. Overridden ones are left out.
    pub(crate) fn methods(&self, class: ClassIndex, name: &str) -> Vec<(ClassIndex, usize)> {
        let mut order = Vec::new();
        let mut current = Some(class);
        while let Some(class) = current {
            order.push(class);
            current = self.list[class.0].superclass;
        }
        let mut next = 0;
        while let Some(class) = order.get(next) {
            for interface in &self.list[class.0].interfaces {
                if !order.contains(interface) {
                    order.push(*interface);
                }
            }
            next += 1;
        }
        // Interfaces that extend others override their methods.
        let chain = order
            .iter()
            .take_while(|class| !self.list[class.0].source.is_interface);
        let start = chain.count();
        order[start..].sort_by_key(|class| std::cmp::Reverse(self.list[class.0].ancestors.len()));
        if self.list[class.0].source.is_interface {
            // `Object` comes last.
            order.sort_by_key(|&other| (other != class, other.0 == 0));
        }

        let viewer = class;
        let mut found: Vec<(ClassIndex, usize)> = Vec::new();
        for declaring in order {
            let info = &self.list[declaring.0];
            for (index, method) in info.methods.iter().enumerate() {
                if method.name != name {
                    continue;
                }
                let signature = self.signature(viewer, (declaring, index));
                let is_inherited = declaring == class
                    || !(method.is_private() || (method.is_static && info.source.is_interface));
                let is_overridden = |&(class, index): &(ClassIndex, usize)| {
                    self.signature(viewer, (class, index)) == signature
                };
                if method.name == name && is_inherited && !found.iter().any(is_overridden) {
                    found.push((declaring, index));
                }
            }
        }
        found
    }

    /// The parameter types of a method as a subclass sees it, which decide whether methods
    /// override each other.
    fn signature(&self, class: ClassIndex, method: (ClassIndex, usize)) -> Vec<JavaType> {
        let declaring = u32::try_from(method.0.0).unwrap_or(u32::MAX);
        let ty = self.class_type(class);
        let view = |&parameter: &JavaType| {
            generics::member_type(ty, declaring, parameter, Side::Out).erased()
        };
        self.method(method).parameters.iter().map(view).collect()
    }

    pub(crate) fn method(&self, (class, index): (ClassIndex, usize)) -> &Method<'a> {
        &self.list[class.0].methods[index]
    }

    /// Finds the method that runs when one is called on an object of a class.
    pub(crate) fn implementation(
        &self,
        class: ClassIndex,
        method: (ClassIndex, usize),
    ) -> Option<(ClassIndex, usize)> {
        let candidates = self.methods(class, self.method(method).name);
        let signature = self.signature(class, method);
        let is_same =
            |&candidate: &(ClassIndex, usize)| self.signature(class, candidate) == signature;
        let found = candidates.into_iter().find(is_same)?;
        let result = self.method(found);
        let is_unique = !self.list[found.0.0].source.is_interface
            || !self.has_other_default(class, found, method);
        (!result.is_abstract && !result.is_static && is_unique).then_some(found)
    }

    /// Whether a class inherits the same method from another interface that is
    /// unrelated to the one of `found`. It has to override the method then.
    fn has_other_default(
        &self,
        class: ClassIndex,
        found: (ClassIndex, usize),
        method: (ClassIndex, usize),
    ) -> bool {
        let signature = self.signature(class, method);
        let declares = |&interface: &ClassIndex| {
            let info = &self.list[interface.0];
            let is_same = |(index, other): (usize, &Method<'_>)| {
                other.name == self.method(method).name
                    && self.signature(class, (interface, index)) == signature
                    && !other.is_static
                    && !other.is_private()
            };
            info.source.is_interface && info.methods.iter().enumerate().any(is_same)
        };
        let ancestors = self.list[class.0].ancestors.iter();
        let declaring: Vec<_> = ancestors
            .map(|&ancestor| ClassIndex(ancestor as usize))
            .filter(declares)
            .collect();
        declaring.iter().any(|&other| {
            // Unless an interface that extends it overrides the method.
            !declaring
                .iter()
                .any(|&sub| sub != other && self.is_subclass(sub, other))
                && other != found.0
                && !self.is_subclass(found.0, other)
        })
    }

    /// Checks the type arguments in the declarations of a class and its members.
    fn check_declared_types(&self, index: ClassIndex) -> Result<(), JavaError> {
        let class = &self.list[index.0];
        if class.is_library {
            return Ok(());
        }
        for &ty in &class.supertypes {
            check_bounds(ty, class.source.position)?;
        }
        for field in &class.fields {
            check_bounds(field.ty, field.source.ty.position)?;
        }
        for (method, source) in class.methods.iter().zip(&class.source.methods) {
            for &ty in method.parameters.iter().chain(&method.result) {
                check_bounds(ty, source.position)?;
            }
        }
        for (method, source) in class.constructors.iter().zip(&class.source.constructors) {
            for &ty in &method.parameters {
                check_bounds(ty, source.position)?;
            }
        }
        Ok(())
    }

    /// Checks the rules for methods that override others, and that a class which is
    /// not abstract implements all abstract methods.
    fn check_overrides(&self, index: ClassIndex) -> Result<(), JavaError> {
        let class = &self.list[index.0];
        if class.is_library {
            return Ok(());
        }
        let ancestors = || {
            class
                .ancestors
                .iter()
                .map(|&ancestor| ClassIndex(ancestor as usize))
        };
        let own_type = self.class_type(index);
        for (own, (method, source)) in class.methods.iter().zip(&class.source.methods).enumerate() {
            let signature = self.signature(index, (index, own));
            let mut is_overriding = false;
            for (inherited, inherited_source) in ancestors().flat_map(|ancestor| {
                let info = &self.list[ancestor.0];
                let methods = info.methods.iter().enumerate();
                methods.map(move |(position, method)| (method, (ancestor, position)))
            }) {
                let (declaring, _) = inherited_source;
                let is_same = inherited.name == method.name
                    && self.signature(index, inherited_source) == signature
                    && !inherited.is_private()
                    && !(method.is_private() && method.is_static);
                if !is_same {
                    continue;
                }
                let position = source.position;
                self.check_separate_method(position, method, (inherited, declaring), index)?;
                is_overriding = true;
                // The variables of both methods correspond by position.
                let variables = generics::pair(&inherited.variables, &method.variables);
                let declaring_number = u32::try_from(declaring.0).unwrap_or(u32::MAX);
                let inherited_result = inherited.result.map(|ty| {
                    generics::member_type(own_type, declaring_number, ty, Side::Out)
                        .substitute(&variables, Side::Out)
                });
                let widens = match (method.result, inherited_result) {
                    (Some(result), Some(inherited)) => {
                        result == inherited
                            || (result.is_reference() && result.widens_to(inherited))
                            || result.erased() == inherited.erased()
                            // A method without type variables can override a generic one.
                            || method.variables.is_empty()
                                && result.is_reference()
                                && result.erased().widens_to(inherited.erased())
                    }
                    (result, inherited) => result == inherited,
                };
                let is_declared = |ty: &&JavaType| {
                    let mut declared = inherited.throws.iter();
                    declared.any(|other| {
                        let view = |ty: JavaType| ty.substitute(&variables, Side::Out).erased();
                        view(**ty).is_subtype(view(*other))
                    })
                };
                let mut checked = method.throws.iter();
                if let Some(ty) =
                    checked.find(|ty| self.checked_exception(**ty).is_some() && !is_declared(ty))
                {
                    return source.position.semantic(format!(
                        "method `{}` cannot throw `{}`, because the one in `{}` does not",
                        method.name, ty, self.list[declaring.0].name
                    ));
                }
                // Without all of its supertypes, a class seems to be unrelated to them.
                if !widens
                    && let Some(JavaType::Class(class)) = method.result
                    && let Some(problem) = &self.list[class.index as usize].problem
                {
                    return Err(problem.clone());
                }
                let problem = if inherited.is_static != method.is_static {
                    "one of them is static"
                } else if inherited.is_final {
                    "that one is final"
                } else if !widens {
                    "the result types do not match"
                } else if inherited.access == Access::Public && method.access < Access::Public {
                    "that one is public"
                } else if inherited.access == Access::Protected && method.access < inherited.access
                {
                    "that one is protected"
                } else if method.access < inherited.access && !self.list[declaring.0].is_library {
                    "this one is private"
                } else {
                    continue;
                };
                return source.position.semantic(format!(
                    "method `{}` cannot override the inherited one, because {problem}",
                    method.name
                ));
            }
            // `@Override` is also allowed on the methods that return a record's components.
            is_overriding |= class.source.record().is_some_and(|record| {
                let mut components = record.components.iter();
                method.parameters.is_empty()
                    && components.any(|component| component.name == method.name)
            });
            if let Some(position) = source.override_position.filter(|_| !is_overriding) {
                return position.semantic(format!(
                    "method `{}` does not override another one",
                    method.name
                ));
            }
        }
        let inherited = || {
            ancestors().flat_map(|ancestor| {
                let methods = 0..self.list[ancestor.0].methods.len();
                methods.map(move |position| (ancestor, position))
            })
        };
        for position in inherited() {
            let method = self.method(position);
            if self.is_mixed_up(index, position, inherited()) {
                return class.source.position.unsupported(format!(
                    "a method `{}` beside the one in `{}`, which is only visible in its package",
                    method.name, self.list[position.0.0].name
                ));
            }
            let is_default = !method.is_abstract && !method.is_static && !method.is_private();
            if !is_default {
                continue;
            }
            let signature = self.signature(index, position);
            let candidates = self.methods(index, method.name).into_iter();
            let mut same =
                candidates.filter(|&candidate| self.signature(index, candidate) == signature);
            if let Some(found) = same.next().filter(|&(declaring, _)| declaring != index)
                && self.list[found.0.0].source.is_interface
                && self.has_other_default(index, found, position)
            {
                return class.source.position.semantic(format!(
                    "`{}` inherits different methods `{}` and must override them",
                    class.source.name, method.name
                ));
            }
        }
        if class.source.is_abstract {
            return Ok(());
        }
        for position in inherited() {
            let method = self.method(position);
            if method.is_abstract && self.implementation(index, position).is_none() {
                return class.source.position.semantic(format!(
                    "class `{}` must be abstract or implement the method `{}`",
                    class.source.name, method.name
                ));
            }
        }
        Ok(())
    }

    /// Whether a class has a method from another package that it does not inherit, but also one
    /// with the same name and parameters from elsewhere. In Java, both exist side by side.
    fn is_mixed_up(
        &self,
        class: ClassIndex,
        hidden: (ClassIndex, usize),
        mut others: impl Iterator<Item = (ClassIndex, usize)>,
    ) -> bool {
        let method = self.method(hidden);
        if method.is_static
            || method.access != Access::Package
            || self.is_inherited(method.access, hidden.0, class)
        {
            return false;
        }
        let signature = self.signature(class, hidden);
        others.any(|other| {
            let info = self.method(other);
            info.name == method.name
                && !info.is_static
                && !info.is_private()
                && !self.is_inherited(method.access, hidden.0, other.0)
                && self.signature(class, other) == signature
        })
    }

    /// Remembers that the program can ask for the constants of an enum by its class.
    pub(crate) fn note_enum(&self, class: ClassIndex) {
        let mut enums = self.enums.borrow_mut();
        if self.list[class.0].source.is_enum() && !enums.contains(&class) {
            enums.push(class);
        }
    }

    /// The enums whose class the code so far can get, by its name or from a constant.
    pub(crate) fn known_enums(&self) -> Vec<ClassIndex> {
        let created = self.created.borrow();
        let enums = self.enums.borrow();
        let classes = (0..self.list.len()).map(ClassIndex);
        classes
            .filter(|class| {
                let has_constants = |(index, other): (usize, &Class<'_>)| {
                    // In bytecode, those with a body are classes like others.
                    created[index]
                        && (other.superclass == Some(*class)
                            || other.outer == Some(*class) && other.source.is_constant_body())
                };
                let info = &self.list[class.0];
                info.source.is_enum()
                    && info.problem.is_none()
                    && (enums.contains(class)
                        || created[class.0]
                        || self.list.iter().enumerate().any(has_constants))
            })
            .collect()
    }

    /// Remembers that the program creates objects of a class.
    pub(crate) fn note_created(&self, class: ClassIndex) {
        self.created.borrow_mut()[class.0] = true;
    }

    /// Lists those of the [instances](Self::instances) of a class that the code so far creates.
    pub(crate) fn created_instances(&self, class: ClassIndex) -> Vec<ClassIndex> {
        let created = self.created.borrow();
        let mut instances = self.instances(class);
        instances.retain(|instance| created[instance.0]);
        instances
    }

    /// Lists the classes, including the given one, whose objects a reference to a class
    /// can refer to.
    pub(crate) fn instances(&self, class: ClassIndex) -> Vec<ClassIndex> {
        let is_instance = |&other: &ClassIndex| {
            !self.list[other.0].source.is_abstract && self.is_subclass(other, class)
        };
        (0..self.list.len())
            .map(ClassIndex)
            .filter(is_instance)
            .collect()
    }

    /// Requests the function that chooses between the methods that override one.
    pub(crate) fn dispatcher(
        &self,
        class: ClassIndex,
        (declaring, index): (ClassIndex, usize),
    ) -> FunctionIndex {
        let key = (class, declaring, index);
        let existing = self.dispatchers.borrow().get(&key).copied();
        existing.unwrap_or_else(|| {
            let function = self.request(class, Code::Dispatch(declaring, index));
            self.dispatchers.borrow_mut().insert(key, function);
            function
        })
    }

    /// The name of a class at run time, as `Class.getName` returns it.
    pub(crate) fn runtime_name(&self, class: ClassIndex) -> String {
        let info = &self.list[class.0];
        if !info.is_library {
            let package = self.package_prefix(class);
            let name = info.name.strip_prefix(&*package).unwrap_or(&info.name);
            return format!("{package}{}", name.replace('.', "$"));
        }
        let package = match &*info.name {
            "NoSuchElementException"
            | "InputMismatchException"
            | "ConcurrentModificationException"
            | "EmptyStackException"
            | "Objects" => "java.util.",
            "IOException"
            | "FileNotFoundException"
            | "UncheckedIOException"
            | "UnsupportedEncodingException"
            | "Appendable"
            | "PrintStream"
            | "InputStream"
            | "InputStreamReader"
            | "Reader"
            | "StringReader"
            | "BufferedReader"
            | "Writer"
            | "StringWriter"
            | "Serializable"
            | "Flushable"
            | "Closeable" => "java.io.",
            "Pattern" | "Matcher" | "PatternSyntaxException" => "java.util.regex.",
            "BigInteger" | "BigDecimal" | "RoundingMode" => "java.math.",
            "Array" => "java.lang.reflect.",
            "Locale" => "java.util.",
            "Charset" | "StandardCharsets" => "java.nio.charset.",
            "SecureRandom" => "java.security.",
            "URLEncoder" | "URLDecoder" => "java.net.",
            "BaseStream"
            | "Stream"
            | "Stream.Builder"
            | "IntStream"
            | "LongStream"
            | "DoubleStream"
            | "Collector"
            | "Collector.Characteristics"
            | "Collectors" => "java.util.stream.",
            "AutoCloseable" => "java.lang.",
            name if name.starts_with("Atomic") || name == "LongAdder" => {
                "java.util.concurrent.atomic."
            }
            "Lock"
            | "Condition"
            | "ReadWriteLock"
            | "ReentrantLock"
            | "ReentrantReadWriteLock"
            | "ReentrantReadWriteLock.ReadLock"
            | "ReentrantReadWriteLock.WriteLock" => "java.util.concurrent.locks.",
            "Callable" => "java.util.concurrent.",
            _ if Some(class) >= self.in_library("Executor") => "java.util.concurrent.",
            _ if Some(class) >= self.in_library("Iterator") => "java.util.",
            _ => "java.lang.",
        };
        format!("{package}{}", info.name.replace('.', "$"))
    }

    /// The name of a class or array type at run time.
    pub(crate) fn name_of(&self, ty: JavaType) -> String {
        match ty {
            JavaType::Class(class) => self.runtime_name(ClassIndex(class.index as usize)),
            JavaType::String => "java.lang.String".to_owned(),
            JavaType::Array(..) => {
                let element = ty.element().unwrap_or(ty);
                let code = match element {
                    JavaType::Boolean => "Z",
                    JavaType::Byte => "B",
                    JavaType::Short => "S",
                    JavaType::Char => "C",
                    JavaType::Int => "I",
                    JavaType::Long => "J",
                    JavaType::Float => "F",
                    JavaType::Double => "D",
                    JavaType::Array(..) => return format!("[{}", self.name_of(element)),
                    _ => return format!("[L{};", self.name_of(element)),
                };
                format!("[{code}")
            }
            _ => ty.to_string(),
        }
    }

    /// Whether creating an object of a class involves running a constructor.
    pub(crate) fn needs_constructor(&self, class: ClassIndex) -> bool {
        let info = &self.list[class.0];
        !info.source.constructors.is_empty()
            || info.source.record().is_some()
            || self.initializes_fields(class)
            || info
                .superclass
                .is_some_and(|class| self.needs_constructor(class))
    }

    /// Whether a class gives initial values to fields of its objects.
    pub(crate) fn initializes_fields(&self, class: ClassIndex) -> bool {
        let is_initialized =
            |field: &Field<'_>| field.member.is_some() && field.source.value.is_some();
        let info = &self.list[class.0];
        !info.source.instance_blocks.is_empty() || info.fields.iter().any(is_initialized)
    }

    /// The class of a type, if it is an enum.
    pub(crate) fn enumeration(&self, ty: JavaType) -> Option<ClassIndex> {
        let JavaType::Class(class) = ty else {
            return None;
        };
        let class = ClassIndex(class.index as usize);
        self.list[class.0].source.is_enum().then_some(class)
    }

    /// Whether a class is declared within a method, or is an inner class of such a one, so that it
    /// can use the variables there.
    pub(crate) fn is_in_method(&self, class: ClassIndex) -> bool {
        let info = &self.list[class.0];
        info.source.is_in_method()
            || info.source.is_inner && info.outer.is_some_and(|outer| self.is_in_method(outer))
    }

    /// Lists a class within a method and the inner classes in it that can use the variables there
    /// as well.
    pub(crate) fn with_inner_classes(&self, class: ClassIndex) -> Vec<ClassIndex> {
        let mut classes = vec![class];
        let mut next = 0;
        while let Some(&outer) = classes.get(next) {
            let is_inner = |class: &Class<'_>| {
                class.outer == Some(outer) && class.source.is_inner && !class.source.is_in_method()
            };
            let inner = (0..self.list.len()).filter(|&index| is_inner(&self.list[index]));
            classes.extend(inner.map(ClassIndex));
            next += 1;
        }
        classes
    }

    /// Requests all methods and constructors of the program, so that all of them are
    /// checked. Constructors that nobody wrote have nothing to check on their own.
    fn request_program(&self) {
        for (index, class) in self.list.iter().enumerate() {
            let index = ClassIndex(index);
            // Compiled programs were checked before, so only what runs matters.
            if self.is_dependency(index) && !self.is_tolerant(index) {
                for method in &class.methods {
                    if matches!(method.code, Code::Method(source) if source.is_main()) {
                        self.callee(index, method);
                    }
                }
            }
            // Classes within methods are compiled along with the code around them.
            if class.is_library || self.is_in_method(index) || self.is_dependency(index) {
                continue;
            }
            let has_constructor = if class.source.is_constant_body() {
                self.initializes_fields(index)
            } else {
                !class.source.is_interface && self.needs_constructor(index)
            };
            let constructors = class.constructors.iter().filter(|_| has_constructor);
            let methods = class.methods.iter().filter(|method| !method.is_abstract);
            for method in methods.chain(constructors) {
                self.callee(index, method);
            }
        }
    }

    /// Requests all code of the library, which otherwise is only compiled when it is used.
    #[cfg(test)]
    pub(crate) fn request_library(&self) {
        for (index, class) in self.list.iter().enumerate() {
            let has_constructors = !class.source.constructors.is_empty();
            let constructors = class.constructors.iter().filter(|_| has_constructors);
            let methods = class.methods.iter().filter(|method| !method.is_abstract);
            for method in methods.chain(constructors) {
                self.callee(ClassIndex(index), method);
            }
            // Strings are arrays, and the class only has static methods.
            if !class.source.is_abstract && class.name != "String" {
                self.note_created(ClassIndex(index));
            }
        }
    }

    /// Finds the initial values that are constant expressions. They can refer to
    /// constants declared later or in other classes, so this repeats until it
    /// finds no more.
    fn evaluate_constants(&mut self) {
        loop {
            let mut found = Vec::new();
            for (class, info) in self.list.iter().enumerate() {
                for (index, field) in info.fields.iter().enumerate() {
                    let Some(value) = &field.source.value else {
                        continue;
                    };
                    if field.initial.is_none() && may_be_constant(value) {
                        // Errors are reported when the initializer is compiled.
                        let checker = MethodChecker::new(self, ClassIndex(class));
                        if let Some(value) = checker.constant(value, field.ty) {
                            found.push((class, index, value));
                        }
                    }
                }
            }
            if found.is_empty() {
                return;
            }
            for (class, index, value) in found {
                let field = &mut self.list[class].fields[index];
                let is_null = matches!(value, ExpressionKind::Constant(Constant::NullRef(_)));
                if field.source.is_final && !is_null {
                    field.constant = Some(value.clone());
                }
                field.initial = Some(value);
            }
        }
    }

    /// Creates the variables. Initial values take effect without running code up
    /// to the first one that is computed; from there on, order matters.
    fn allocate_globals(&mut self) {
        let mut initializers = Vec::new();
        // A class is initialized after its superclass, which has fewer ancestors.
        let mut order: Vec<usize> = (0..self.list.len()).collect();
        order.sort_by_key(|&index| self.list[index].ancestors.len());
        for index in order {
            let superclass = self.list[index].superclass;
            let depends = superclass.is_some_and(|class| initializers.contains(&class.0));
            let class = &mut self.list[index];
            let blocks = &class.source.static_blocks;
            let first_block = blocks.first().map(|block| block.field_count);
            let mut needs_code = false;
            for (position, field) in class.fields.iter_mut().enumerate() {
                needs_code |= first_block.is_some_and(|first| first <= position);
                if field.constant.is_some() || field.member.is_some() {
                    continue;
                }
                // Strings are not constants of NIR, so assigning them takes code.
                let initial = match field.initial {
                    Some(ExpressionKind::Constant(value)) => Some(value),
                    _ => None,
                };
                needs_code |= field.source.value.is_some() && initial.is_none();
                needs_code |= field.problem.is_some();
                let initial = initial.filter(|_| !needs_code);
                field.global = Some(GlobalIndex(self.globals.len()));
                self.globals.push(hir::Global {
                    name: format!("{}.{}", class.name, field.source.name),
                    initial: initial.unwrap_or_else(|| field.ty.zero()),
                });
            }
            if needs_code || depends || first_block.is_some() {
                initializers.push(index);
            }
        }
        for index in initializers {
            let [started, unusual] = ["started", "unusual"].map(|state| {
                self.globals.push(hir::Global {
                    name: format!("{}.<clinit> {state}", self.list[index].name),
                    initial: Constant::Bool(false),
                });
                GlobalIndex(self.globals.len() - 1)
            });
            self.list[index].initializer = Some(Initializer { started, unusual });
            // Those of libraries are requested when their class is used.
            if !self.list[index].is_library && !self.is_dependency(ClassIndex(index)) {
                self.initializer(ClassIndex(index));
            }
        }
    }

    /// Returns the function that initializes a class, if there is one.
    pub(crate) fn initializer(&self, class: ClassIndex) -> Option<FunctionIndex> {
        let info = &self.list[class.0];
        info.initializer?;
        let function = info.initializer_function.get().unwrap_or_else(|| {
            let function = self.request(class, Code::Initializer);
            info.initializer_function.set(Some(function));
            function
        });
        self.note_direct(function);
        Some(function)
    }

    /// Remembers that the current code uses a function, if it belongs to the program itself.
    fn note_direct(&self, function: FunctionIndex) {
        let Some((current, position)) = self.current.get() else {
            return;
        };
        let (class, _) = self.functions.borrow()[current];
        if !self.list[class.0].is_library && !self.is_tolerant(class) {
            let mut direct = self.direct.borrow_mut();
            direct.entry(function.0).or_insert(position);
        }
    }

    /// Adds the place in the program that uses a function directly to an error, if there is one.
    pub(crate) fn directly_needed(&self, function: usize, error: JavaError) -> Option<JavaError> {
        let position = self.direct.borrow().get(&function).copied()?;
        Some(JavaError {
            needed_by: Some((position.file, position.line)),
            ..error
        })
    }

    /// Remembers that a library has something that is not supported, and describes it.
    pub(crate) fn note_unsupported(&self, error: &JavaError) -> String {
        let path = self.paths.get(error.file as usize);
        let path = path.map_or("", |path| path);
        let (line, column) = (error.line, error.column);
        let message = format!("{} ({path}:{line}:{column})", error.description());
        self.failure
            .borrow_mut()
            .get_or_insert_with(|| error.clone());
        let mut known = self.unsupported.borrow_mut();
        if !known.contains(&message) {
            known.push(message.clone());
        }
        message
    }

    /// Remembers that the program creates arrays of a type.
    pub(crate) fn note_array(&self, ty: JavaType) {
        let mut arrays = self.arrays.borrow_mut();
        if !arrays.contains(&ty) {
            arrays.push(ty);
        }
    }

    pub(crate) fn request(&self, class: ClassIndex, code: Code<'a>) -> FunctionIndex {
        let mut functions = self.functions.borrow_mut();
        functions.push((class, code));
        self.origins.borrow_mut().push(self.current.get());
        FunctionIndex(functions.len() - 1)
    }

    /// Remembers which function is being compiled.
    pub(crate) fn start_function(&self, function: usize) {
        let (class, _) = self.functions.borrow()[function];
        let position = self.list[class.0].source.position;
        self.current.set(Some((function, position)));
    }

    /// Remembers the call that is being compiled, which can request functions.
    pub(crate) fn note_call(&self, position: Position) {
        let current = self.current.get();
        self.current
            .set(current.map(|(function, _)| (function, position)));
    }

    /// Adds the place in the program to an error that is in a dependency, or that came up while
    /// compiling the code of one.
    pub(crate) fn needed(&self, mut error: JavaError) -> JavaError {
        let is_tolerant = |file| file != 0 && self.packages.is_dependency(file);
        if error.needed_by.is_some() || !is_tolerant(error.file) {
            return error;
        }
        let origins = self.origins.borrow();
        let mut current = self.current.get();
        // Requests come from functions with a lower number, so this ends.
        while let Some((function, position)) = current {
            if (position.file as usize) < self.packages.file_count() as usize
                && !is_tolerant(position.file)
            {
                error.needed_by = Some((position.file, position.line));
                break;
            }
            current = origins[function].filter(|(other, _)| *other < function);
        }
        error
    }

    /// Why the code of a class that is used cannot be compiled.
    pub(crate) fn check_code(&self, class: ClassIndex) -> Result<(), JavaError> {
        match &self.list[class.0].code_problem {
            Some(problem) => Err(problem.clone()),
            None => Ok(()),
        }
    }

    /// Checks the classes that objects are created of, even if they have no code.
    pub(crate) fn check_created(&self) -> Result<(), JavaError> {
        let created = self.created.borrow();
        let mut created = (0..self.list.len()).filter(|&index| created[index]);
        created.try_for_each(|index| self.check_code(ClassIndex(index)))
    }

    /// Finds a class by the name that code in class `from` uses.
    pub(crate) fn find(&self, name: &str, from: ClassIndex) -> Option<ClassIndex> {
        let mut surrounding = Some(from);
        while let Some(index) = surrounding {
            let class = &self.list[index.0];
            if class.source.simple_name == name {
                return Some(index);
            }
            let is_visible = |&nested: &ClassIndex| self.can_use_class(nested, from);
            if let Some(nested) = self.find_member(index, name).filter(is_visible) {
                return Some(nested);
            }
            // A class within a method is hidden by those of the classes between.
            let simple_name = without_number(name);
            if simple_name != name
                && let Some(nested) = self.find_member(index, simple_name).filter(is_visible)
            {
                return Some(nested);
            }
            surrounding = class.outer;
        }
        self.find_in_file(name, from)
    }

    pub(crate) fn find_nested(&self, outer: ClassIndex, name: &str) -> Option<ClassIndex> {
        self.nested.get(&(outer, name)).copied()
    }

    /// Finds a class within another one or its supertypes, which can be cyclic while they are not
    /// checked yet.
    pub(crate) fn find_member(&self, class: ClassIndex, name: &str) -> Option<ClassIndex> {
        let mut classes = vec![class];
        let mut next = 0;
        while let Some(&class) = classes.get(next) {
            if let Some(nested) = self.find_nested(class, name) {
                return Some(nested);
            }
            let info = &self.list[class.0];
            for &supertype in info.superclass.iter().chain(&info.interfaces) {
                if supertype != OBJECT_CLASS && !classes.contains(&supertype) {
                    classes.push(supertype);
                }
            }
            next += 1;
        }
        None
    }

    /// Finds the class that names separated by dots begin with, and how many of the
    /// names belong to it. Fields take precedence over nested classes.
    pub(crate) fn find_path(
        &self,
        path: &[String],
        from: ClassIndex,
    ) -> Option<(ClassIndex, usize)> {
        let (mut class, mut count) = match self.find(path.first()?, from) {
            Some(class) => (class, 1),
            None => self.find_in_package(path, from)?,
        };
        while let Some(name) = path.get(count) {
            if self.find_field(class, name).is_some() {
                break;
            }
            let nested = self.find_member(class, name);
            let Some(nested) = nested.filter(|&nested| self.can_use_class(nested, from)) else {
                break;
            };
            class = nested;
            count += 1;
        }
        Some((class, count))
    }

    /// Finds a class of the library by its full name.
    pub(crate) fn find_in_library(&self, path: &[String]) -> Option<(ClassIndex, usize)> {
        let names: Vec<&str> = path.iter().map(String::as_str).collect();
        let count = match names[..] {
            ["java", "util", "concurrent", "atomic" | "locks", _, ..] => 4,
            [
                "java",
                "util",
                "function" | "regex" | "stream" | "concurrent",
                _,
                ..,
            ] => 3,
            ["java", "lang", "reflect", _, ..] | ["java", "nio", "charset", _, ..] => 3,
            [
                "java",
                "lang" | "util" | "io" | "math" | "net" | "security",
                _,
                ..,
            ] => 2,
            _ => return None,
        };
        let class = self.in_library(names[count])?;
        (!names[count].starts_with('$')).then_some((class, count + 1))
    }

    /// Finds a field that a class has or inherits, with the class that declares it.
    pub(crate) fn find_field(&self, class: ClassIndex, name: &str) -> Option<(ClassIndex, usize)> {
        let info = &self.list[class.0];
        let own = info
            .fields
            .iter()
            .position(|field| field.source.name == name);
        if let Some(field) = own {
            return Some((class, field));
        }
        let mut supertypes = info.superclass.iter().chain(&info.interfaces);
        supertypes.find_map(|&supertype| {
            let (declaring, field) = self.find_field(supertype, name)?;
            // Other fields exist in the objects, but are not inherited.
            let access = self.list[declaring.0].fields[field].source.access;
            self.is_inherited(access, declaring, class)
                .then_some((declaring, field))
        })
    }

    /// The class around a class that is not nested itself. All code within it can use
    /// private members.
    pub(crate) fn outermost(&self, mut class: ClassIndex) -> ClassIndex {
        while let Some(outer) = self.list[class.0].outer {
            class = outer;
        }
        class
    }

    /// Finds a class of the library.
    pub(crate) fn in_library(&self, name: &str) -> Option<ClassIndex> {
        self.library.get(name).copied()
    }

    /// Finds out how to call a method, requesting its compilation if necessary.
    pub(crate) fn callee(&self, class: ClassIndex, method: &Method<'a>) -> Callee {
        match &method.target {
            Target::Runtime(function) => Callee::Runtime(function),
            Target::Intrinsic(intrinsic) => Callee::Intrinsic(*intrinsic),
            Target::Function(index) => {
                let function = index.get().unwrap_or_else(|| {
                    let new = self.request(class, method.code);
                    index.set(Some(new));
                    new
                });
                self.note_direct(function);
                Callee::Function(function)
            }
        }
    }
}

/// Creates type variables without their bounds.
fn unbounded(parameters: &[ast::TypeParameter]) -> Vec<JavaType> {
    let variable = |parameter: &ast::TypeParameter| {
        let variable = VariableType::new(generics::new_variable(), &parameter.name, OBJECT);
        JavaType::Variable(variable)
    };
    parameters.iter().map(variable).collect()
}

/// What a call refers to in HIR.
pub(crate) enum Callee {
    Function(FunctionIndex),
    Runtime(&'static RuntimeFunction),
    Intrinsic(Intrinsic),
}

/// Checks that the last of several methods differs from the others.
fn require_new(methods: &[Method<'_>], position: Position) -> Result<(), JavaError> {
    let Some((last, others)) = methods.split_last() else {
        return Ok(());
    };
    let erased = |method: &Method<'_>| -> Vec<JavaType> {
        method.parameters.iter().map(|ty| ty.erased()).collect()
    };
    let is_same = |other: &Method<'_>| other.name == last.name && erased(other) == erased(last);
    if others.iter().any(is_same) {
        return position.semantic(format!(
            "method `{}` is already defined with the same parameter types",
            last.name
        ));
    }
    Ok(())
}

/// Checks the methods that a record declares to return its components, which are its
/// first fields.
fn check_accessors(
    record: &ast::Record,
    fields: &[Field<'_>],
    methods: &[Method<'_>],
    source: &ast::Class,
) -> Result<(), JavaError> {
    for (component, field) in record.components.iter().zip(fields) {
        let is_accessor =
            |method: &Method<'_>| method.name == component.name && method.parameters.is_empty();
        if let Some(index) = methods.iter().position(is_accessor)
            && let method = &methods[index]
            && (method.access != Access::Public
                || method.is_static
                || method.result != Some(field.ty))
        {
            return source.methods[index].position.semantic(format!(
                "method `{}` must be public, not static, and return {}, like the component",
                component.name, field.ty
            ));
        }
    }
    Ok(())
}

/// Checks that a constructor names its parameters like the components of the record.
fn check_names(record: &ast::Record, constructor: &ast::Constructor) -> Result<(), JavaError> {
    for (component, parameter) in record.components.iter().zip(&constructor.parameters) {
        if component.name != parameter.name {
            return parameter.position.semantic(format!(
                "this parameter must be called `{}`, like the component of the record",
                component.name
            ));
        }
    }
    Ok(())
}

/// Finds the runtime function behind a native library method.
fn native(name: &str) -> Option<&'static RuntimeFunction> {
    runtime::find(&format!("neon_math_{name}"))
        .or_else(|| runtime::find(&format!("neon_java_{name}")))
        .or_else(|| {
            runtime::find(&format!("neon_{name}")).filter(|_| {
                let mut kinds = ["thread_", "monitor_", "class_"].iter();
                kinds.any(|kind| name.starts_with(kind))
            })
        })
}

/// Whether an expression consists only of what constant expressions may contain.
fn may_be_constant(expression: &ast::Expression) -> bool {
    match &expression.kind {
        ast::ExpressionKind::Literal(_) | ast::ExpressionKind::Name(_) => true,
        ast::ExpressionKind::Unary(_, operand) | ast::ExpressionKind::Cast(_, operand) => {
            may_be_constant(operand)
        }
        ast::ExpressionKind::Binary(_, lhs, rhs) => may_be_constant(lhs) && may_be_constant(rhs),
        ast::ExpressionKind::Conditional(condition, then_value, else_value) => {
            [condition, then_value, else_value]
                .into_iter()
                .all(|operand| may_be_constant(operand))
        }
        ast::ExpressionKind::Call { .. }
        | ast::ExpressionKind::MethodCall { .. }
        | ast::ExpressionKind::Member(..)
        | ast::ExpressionKind::Index(..)
        | ast::ExpressionKind::This
        | ast::ExpressionKind::Super
        | ast::ExpressionKind::InstanceOf { .. }
        | ast::ExpressionKind::SuperCall { .. }
        | ast::ExpressionKind::New(..)
        | ast::ExpressionKind::NewArray(..)
        | ast::ExpressionKind::Elements(..)
        | ast::ExpressionKind::Assign { .. }
        | ast::ExpressionKind::Step { .. }
        | ast::ExpressionKind::EnumConstant { .. }
        | ast::ExpressionKind::NewAnonymous { .. }
        | ast::ExpressionKind::OuterThis(_)
        | ast::ExpressionKind::ClassLiteral(_)
        | ast::ExpressionKind::QualifiedNew { .. }
        | ast::ExpressionKind::Lambda(_)
        | ast::ExpressionKind::MethodReference(_)
        | ast::ExpressionKind::Switch(_) => false,
    }
}
