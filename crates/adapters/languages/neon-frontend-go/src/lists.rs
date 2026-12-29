//! Strings, slices and arrays, which consist of several values. [`Types`] describes them.
//!
//! The first part of a value can have effects, and evaluates what the others need. The others
//! are constants or variables. So all parts have to be evaluated once and in order.
//!
//! [`Types`]: crate::types::Types

use neon_abi::runtime;
use neon_hir as hir;
use neon_hir::{ExpressionKind, GlobalIndex, LocalId};
use neon_nir::{BinaryOp as Nir, Constant, ConvertOp, FieldIndex, HeapTypeId, IntPredicate, Type};

use crate::ast::{self, BinaryOp, ElementValue};
use crate::check::{Builtin, Checker, Entity, Result, constant};
use crate::error::Position;
use crate::helpers::{Helper, assign, binary};
use crate::number::Number;
use crate::places::object_operand;
use crate::types::{GoType, Value};
use crate::values::{Operand, OperandKind, convert, value_of};

/// From how many elements on constant numbers are copied instead of assigned one by one.
const MINIMUM_COPIED: usize = 8;

/// The most elements of a composite literal that are not all in the source code.
const MAXIMUM_LITERAL: i64 = 1 << 32;

/// An array and the position of the first element that is meant.
pub(crate) type Start = (hir::Expression, hir::Expression);

/// An index, or a bound of a slice.
pub(crate) struct Index {
    /// An `i64`.
    pub(crate) value: hir::Expression,
    pub(crate) is_unsigned: bool,
    constant: Option<i64>,
}

impl Checker<'_> {
    // Values and their parts

    /// Creates an operand from the parts of a value.
    pub(crate) fn operand(&self, ty: GoType, mut parts: Vec<hir::Expression>) -> Operand {
        let kind = if ty.is_scalar() && !parts.is_empty() {
            OperandKind::Value(parts.swap_remove(0))
        } else {
            OperandKind::Parts(parts)
        };
        Operand {
            position: Position::LIBRARY,
            ty,
            kind,
            is_addressable: false,
        }
    }

    pub(crate) fn operand_at(
        &self,
        position: Position,
        ty: GoType,
        parts: Vec<hir::Expression>,
    ) -> Operand {
        Operand {
            position,
            ..self.operand(ty, parts)
        }
    }

    /// Returns the parts of a value whose type is not untyped.
    pub(crate) fn parts_of(&mut self, operand: Operand) -> Vec<hir::Expression> {
        match operand.kind {
            OperandKind::Parts(parts) => parts,
            OperandKind::Object(object) => {
                let mut output = Vec::new();
                let object = self.keep(object, &mut output);
                let parts = self.object_parts(&object, operand.ty, &mut output);
                Self::bundle(output, parts)
            }
            OperandKind::Constant(Value::Text(text)) => {
                let array = self.types.array_of(GoType::Uint8);
                let length = int(text.len() as i64);
                let ty = Type::Ref(array);
                if text.is_empty() {
                    return vec![null(ty), int(0), length];
                }
                let array = make(ty, ExpressionKind::DataArray(array, text));
                vec![array, int(0), length]
            }
            _ => vec![value_of(operand)],
        }
    }

    /// The parts of a variable.
    pub(crate) fn local_parts(&mut self, first: LocalId, ty: GoType) -> Vec<hir::Expression> {
        let types = self.types.parts(ty).into_iter().enumerate();
        types
            .map(|(index, ty)| local(LocalId(first.0 + index), ty))
            .collect()
    }

    /// The parts of a global variable. All of them are read at the same time.
    pub(crate) fn global_parts(&mut self, first: GlobalIndex, ty: GoType) -> Vec<hir::Expression> {
        let types = self.types.parts(ty);
        let read = |index: usize| {
            let global = GlobalIndex(first.0 + index);
            make(types[index], ExpressionKind::Global(global))
        };
        let mut statements = Vec::new();
        let mut parts = vec![read(0)];
        for index in 1..types.len() {
            parts.push(self.keep(read(index), &mut statements));
        }
        Self::bundle(statements, parts)
    }

    /// The parts of the zero value of a type.
    pub(crate) fn zero(&mut self, ty: GoType) -> Vec<hir::Expression> {
        let mut parts = Vec::new();
        for leaf in self.types.leaves(ty) {
            if let (Some(length), Some(element)) =
                (self.types.length(leaf), self.types.element(leaf))
            {
                parts.push(self.new_array(element, int(length)));
                continue;
            }
            let types = self.types.parts(leaf).into_iter();
            parts.extend(types.map(|ty| constant(zero_constant(ty))));
        }
        if parts.iter().filter(|part| !is_constant(part)).count() > 1 {
            // Only the first part may have effects.
            let mut output = Vec::new();
            let kept = parts.into_iter().map(|part| self.keep(part, &mut output));
            let kept = kept.collect();
            return Self::bundle(output, kept);
        }
        if let Some(created) = parts.iter().skip(1).position(|part| !is_constant(part)) {
            let mut output = Vec::new();
            let part = std::mem::replace(&mut parts[created + 1], int(0));
            parts[created + 1] = self.keep(part, &mut output);
            return Self::bundle(output, parts);
        }
        parts
    }

    /// Creates an array of NIR whose elements are zero values.
    fn new_array(&mut self, element: GoType, length: hir::Expression) -> hir::Expression {
        let array = self.types.array_of(element);
        let kind = ExpressionKind::NewArray(array, Box::new(length));
        make(Type::Ref(array), kind)
    }

    /// Evaluates an expression now, and returns one for its value that has no effects and stays
    /// the same.
    pub(crate) fn keep(
        &mut self,
        value: hir::Expression,
        output: &mut Vec<hir::Statement>,
    ) -> hir::Expression {
        if matches!(value.kind, ExpressionKind::Constant(_)) {
            return value;
        }
        let ty = value.ty.unwrap_or(Type::Bool);
        let location = value.location;
        let id = self.temporary(ty);
        output.push(hir::Statement::Declare(id, Some(value)));
        hir::Expression {
            location,
            ..local(id, ty)
        }
    }

    /// Evaluates the first part of a value, so that no part has effects. They are only valid
    /// until a statement of the program changes a variable.
    pub(crate) fn settle(
        &mut self,
        mut parts: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) -> Vec<hir::Expression> {
        if let Some(first) = parts.first_mut()
            && !matches!(
                first.kind,
                ExpressionKind::Constant(_) | ExpressionKind::Local(_)
            )
        {
            let value = std::mem::replace(first, int(0));
            *first = self.keep(value, output);
        }
        parts
    }

    /// Returns the parts of a value that can be stored. Arrays that belong to a variable are
    /// copied.
    pub(crate) fn by_value(&mut self, operand: Operand) -> Vec<hir::Expression> {
        let ty = operand.ty;
        let is_copied = operand.is_addressable && self.types.is_compound(ty);
        let parts = self.parts_of(operand);
        let leaves = if is_copied {
            self.types.leaves(ty)
        } else {
            Vec::new()
        };
        if !leaves.iter().any(|&leaf| self.types.length(leaf).is_some()) {
            return parts;
        }
        let mut output = Vec::new();
        let mut parts = self.settle(parts, &mut output);
        let mut next = 0;
        for leaf in leaves {
            let count = self.types.parts_count(leaf);
            if let (Some(length), Some(element)) =
                (self.types.length(leaf), self.types.element(leaf))
            {
                let target = self.zero(leaf).swap_remove(0);
                let target = self.keep(target, &mut output);
                let source = std::mem::replace(&mut parts[next], target.clone());
                self.move_elements(
                    element,
                    (target, int(0)),
                    (source, int(0)),
                    int(length),
                    &mut output,
                );
            }
            next += count;
        }
        Self::bundle(output, parts)
    }

    /// Evaluates a value now. The result does not change if the program changes variables.
    pub(crate) fn detach(
        &mut self,
        operand: Operand,
        output: &mut Vec<hir::Statement>,
    ) -> Vec<hir::Expression> {
        let parts = self.by_value(operand);
        let parts = parts.into_iter().map(|part| self.keep(part, output));
        parts.collect()
    }

    /// Returns the parts of values that are stored one after the other. If there are several,
    /// all are evaluated first.
    pub(crate) fn all_parts(
        &mut self,
        values: Vec<Operand>,
        output: &mut Vec<hir::Statement>,
    ) -> Vec<Vec<hir::Expression>> {
        if values.len() == 1 {
            return values
                .into_iter()
                .map(|value| self.by_value(value))
                .collect();
        }
        let values = values.into_iter();
        values.map(|value| self.detach(value, output)).collect()
    }

    // Elements

    /// Returns the parts of an element. The operands must have no effects, and the index must be
    /// valid. An array is the one that belongs to the element.
    pub(crate) fn element(
        &mut self,
        array: hir::Expression,
        index: hir::Expression,
        ty: GoType,
        output: &mut Vec<hir::Statement>,
    ) -> Vec<hir::Expression> {
        let index = self.settle(vec![index], output).swap_remove(0);
        if self.types.length(ty).is_some() {
            return vec![self.inner(array, index, ty, output)];
        }
        if self.types.fields(ty).is_some() {
            let object = self.inner(array, index, ty, output);
            return self.object_parts(&object, ty, output);
        }
        let stored = self.types.stored(ty);
        let get = ExpressionKind::ArrayGet(Box::new(array), Box::new(index));
        let get = make(stored, get);
        if self.types.element(ty).is_none() {
            return vec![get];
        }
        let object = self.keep(get, output);
        let types = self.types.parts(ty);
        let mut parts = Vec::new();
        let mut reads = Vec::new();
        for (field, ty) in types.into_iter().enumerate() {
            let id = self.temporary(ty);
            output.push(hir::Statement::Declare(
                id,
                Some(constant(zero_constant(ty))),
            ));
            let get = ExpressionKind::GetField(Box::new(object.clone()), field_index(field));
            reads.push(assign(id, make(ty, get)));
            parts.push(local(id, ty));
        }
        output.push(hir::Statement::If {
            condition: compare(IntPredicate::Ne, object, null(stored)),
            then_body: reads,
            else_body: Vec::new(),
        });
        parts
    }

    /// Stores a value in an array. The conditions for [`element`](Self::element) apply. If the
    /// array is new, nothing else refers to its elements yet.
    pub(crate) fn store_element(
        &mut self,
        (array, index): Start,
        ty: GoType,
        parts: Vec<hir::Expression>,
        is_new: bool,
        output: &mut Vec<hir::Statement>,
    ) {
        let mut parts = self.settle(parts, output);
        let index = self.settle(vec![index], output).swap_remove(0);
        if let (Some(length), Some(element), false) =
            (self.types.length(ty), self.types.element(ty), is_new)
        {
            let target = self.inner(array, index, ty, output);
            let source = parts.swap_remove(0);
            self.move_elements(
                element,
                (target, int(0)),
                (source, int(0)),
                int(length),
                output,
            );
            return;
        }
        if self.types.fields(ty).is_some() && !is_new {
            let object = self.inner(array, index, ty, output);
            self.store_object(&object, ty, parts, output);
            return;
        }
        let stored = self.types.stored(ty);
        let value = if self.types.fields(ty).is_some() {
            self.new_object(ty, parts, output)
        } else if parts.len() == 1 {
            parts.swap_remove(0)
        } else {
            let object = ExpressionKind::NewObject(self.types.box_of(ty));
            let object = self.keep(make(stored, object), output);
            for (field, part) in parts.into_iter().enumerate() {
                let ty = part.ty.unwrap_or(Type::I64);
                let set = ExpressionKind::SetField(
                    Box::new(object.clone()),
                    field_index(field),
                    Box::new(part),
                );
                output.push(hir::Statement::Expression(make(ty, set)));
            }
            object
        };
        let set = ExpressionKind::ArraySet(Box::new(array), Box::new(index), Box::new(value));
        output.push(hir::Statement::Expression(make(stored, set)));
    }

    /// Copies elements of a type between arrays, which can overlap. The operands must have no
    /// effects.
    pub(crate) fn move_elements(
        &mut self,
        element: GoType,
        (target, target_start): Start,
        (source, source_start): Start,
        count: hir::Expression,
        output: &mut Vec<hir::Statement>,
    ) {
        let mut arguments = vec![target, target_start, source, source_start, count];
        let call = if self.types.is_compound(element) {
            ExpressionKind::Call(self.helper(Helper::Move(element)), arguments)
        } else {
            let any = Type::Ref(self.types.any_array());
            for index in [0, 2] {
                let array = std::mem::replace(&mut arguments[index], int(0));
                arguments[index] = make(any, ExpressionKind::Cast(Box::new(array)));
            }
            arguments.push(int(self.types.stored_size(element)));
            ExpressionKind::RuntimeCall(&runtime::COPY_ELEMENTS, arguments)
        };
        output.push(statement(call));
    }

    /// Returns the array, start and length of a list or string.
    pub(crate) fn extent(
        &self,
        ty: GoType,
        parts: Vec<hir::Expression>,
    ) -> (hir::Expression, hir::Expression, hir::Expression) {
        let mut parts = parts.into_iter();
        let mut next = || parts.next().unwrap_or_else(|| int(0));
        let array = next();
        match self.types.length(ty) {
            Some(length) => (array, int(0), int(length)),
            None => (array, next(), next()),
        }
    }

    // Indexing and slicing

    /// Checks an index. For constants, `length` is the number that they must be less than.
    pub(crate) fn index(&mut self, source: &ast::Expression, length: Option<i64>) -> Result<Index> {
        let index = self.bound(source)?;
        if let (Some(constant), Some(length)) = (index.constant, length)
            && constant >= length
        {
            let message = format!("index {constant} out of bounds [0:{length}]");
            return source.position.semantic(message);
        }
        Ok(index)
    }

    /// Checks an integer that must not be negative.
    fn bound(&mut self, source: &ast::Expression) -> Result<Index> {
        let operand = self.expression(source)?;
        self.bound_of(operand)
    }

    fn bound_of(&mut self, mut operand: Operand) -> Result<Index> {
        let position = operand.position;
        if operand.ty.is_untyped() {
            operand = convert(self, operand, GoType::Int, "index")?;
        }
        let ty = operand.ty;
        if !self.types.all(ty, GoType::is_integer) {
            let ty = self.types.name(ty);
            return position.semantic(format!("index of type {ty} must be integer"));
        }
        let mut known = None;
        if let OperandKind::Constant(Value::Number(number)) = &operand.kind {
            if number.is_negative() {
                return position.semantic(format!("index {number} must not be negative"));
            }
            if GoType::Int.represent(number).is_err() {
                return position.semantic(format!("index {number} overflows int"));
            }
            known = Some(number.low_bits());
        }
        let value = match known {
            Some(known) => int(known),
            None => crate::values::cast(value_of(operand), ty, GoType::Int64),
        };
        Ok(Index {
            value,
            is_unsigned: ty.is_unsigned(),
            constant: known,
        })
    }

    pub(crate) fn index_expression(
        &mut self,
        position: Position,
        list: &ast::Expression,
        index: &ast::Expression,
    ) -> Result<Operand> {
        let list = self.expression(list)?;
        let mut output = Vec::new();
        let list = self.follow_array(list, &mut output);
        let value = self.index_value(position, list, index)?;
        Ok(self.with_effects(output, value))
    }

    /// Goes from a pointer to an array to the array itself. Other values stay as they are.
    pub(crate) fn follow_array(
        &mut self,
        list: Operand,
        output: &mut Vec<hir::Statement>,
    ) -> Operand {
        let position = list.position;
        let Some(target) = self.types.target(list.ty) else {
            return list;
        };
        if self.types.length(target).is_none() {
            return list;
        }
        let parts = self.parts_of(list);
        let parts = parts
            .into_iter()
            .map(|part| self.keep(part, output))
            .collect::<Vec<_>>();
        if let Some(pointer) = parts.first() {
            self.check_pointer(position, pointer, output);
        }
        Operand {
            is_addressable: true,
            ..self.operand_at(position, target, parts)
        }
    }

    pub(crate) fn index_value(
        &mut self,
        position: Position,
        list: Operand,
        index: &ast::Expression,
    ) -> Result<Operand> {
        let ty = list.ty;
        if self.types.entry(ty).is_some() {
            return Ok(self.map_index(position, list, index)?.swap_remove(0));
        }
        let Some(element) = self.types.element(ty) else {
            let ty = self.types.name(ty);
            return position.semantic(format!("cannot index a value of type {ty}"));
        };
        let is_addressable = match self.types.underlying(ty) {
            GoType::Slice(_) => true,
            GoType::Array(_) => list.is_addressable,
            _ => false,
        };
        let known_length = match &list.kind {
            OperandKind::Constant(Value::Text(text)) => Some(text.len() as i64),
            _ => self.types.length(ty),
        };
        let index = self.index(index, known_length)?;
        let mut output = Vec::new();
        let parts = self.parts_of(list);
        let parts = self.settle(parts, &mut output);
        let (array, start, length) = self.extent(ty, parts);
        let value = self.settle(vec![index.value], &mut output).swap_remove(0);
        if index.constant.is_none() || known_length.is_none() {
            check_bound(
                self,
                position,
                runtime::GO_INDEX,
                (&value, index.is_unsigned),
                &length,
                &mut output,
            );
        }
        let index = add(start, value);
        if self.types.fields(element).is_some() {
            let index = self.settle(vec![index], &mut output).swap_remove(0);
            let object = self.inner(array, index, element, &mut output);
            let value = Operand {
                position,
                is_addressable,
                ..object_operand(element, object)
            };
            return Ok(self.with_effects(output, value));
        }
        let parts = self.element(array, index, element, &mut output);
        let parts = Self::bundle(output, parts);
        Ok(Operand {
            is_addressable,
            ..self.operand_at(position, element, parts)
        })
    }

    pub(crate) fn slice_expression(
        &mut self,
        position: Position,
        list: &ast::Expression,
        bounds: &[Option<Box<ast::Expression>>; 3],
    ) -> Result<Operand> {
        let list = self.expression(list)?;
        let mut output = Vec::new();
        let list = self.follow_array(list, &mut output);
        let ty = list.ty;
        let Some(element) = self.types.element(ty) else {
            let ty = self.types.name(ty);
            return position.semantic(format!("cannot slice a value of type {ty}"));
        };
        if self.types.length(ty).is_some() && !list.is_addressable {
            return position.semantic("cannot slice an array that is not a variable");
        }
        let result = match self.types.underlying(ty) {
            GoType::String if bounds[2].is_some() => {
                return position.semantic("cannot use 3-index slice of a string");
            }
            GoType::String => ty.default(),
            // Slicing a slice does not change its type.
            GoType::Slice(_) => ty,
            _ => self.types.slice(element),
        };
        let known_length = match &list.kind {
            OperandKind::Constant(Value::Text(text)) => Some(text.len() as i64),
            _ => self.types.length(ty),
        };
        let parts = self.parts_of(list);
        let parts = self.settle(parts, &mut output);
        let capacity = parts.get(3).cloned();
        let (array, start, length) = self.extent(ty, parts);
        let is_slice = capacity.is_some();
        let capacity = capacity.unwrap_or_else(|| length.clone());

        let mut values = Vec::new();
        let mut known = Vec::new();
        for bound in bounds {
            let Some(source) = bound else {
                values.push(None);
                continue;
            };
            let bound = self.index(source, known_length.map(|length| length + 1))?;
            if let Some(constant) = bound.constant {
                if known.last().is_some_and(|&last| last > constant) {
                    return source.position.semantic("invalid slice indices");
                }
                known.push(constant);
            }
            let value = self.settle(vec![bound.value], &mut output).swap_remove(0);
            values.push(Some((value, bound.is_unsigned)));
        }
        // Go compares from the last bound to the first.
        let mut check = |problem, bound: &Option<(hir::Expression, bool)>, limit: &_| {
            if let Some((value, is_unsigned)) = bound {
                check_bound(
                    self,
                    position,
                    problem,
                    (value, *is_unsigned),
                    limit,
                    &mut output,
                );
            }
        };
        let [low, high, limit] = [0, 1, 2].map(|index| values[index].take());
        let choose = |for_slice, for_others| if is_slice { for_slice } else { for_others };
        if let Some((value, _)) = &limit {
            let problem = choose(runtime::GO_LIMIT_CAPACITY, runtime::GO_LIMIT_LENGTH);
            check(problem, &limit, &capacity);
            check(runtime::GO_HIGH, &high, value);
        } else {
            let problem = choose(runtime::GO_HIGH_CAPACITY, runtime::GO_HIGH_LENGTH);
            check(problem, &high, &capacity);
        }
        let end = high.map_or(length, |(high, _)| high);
        let problem = if limit.is_some() {
            runtime::GO_LOW_OF_THREE
        } else {
            runtime::GO_LOW
        };
        check(problem, &low, &end);
        let low = low.map_or_else(|| int(0), |(low, _)| low);
        let capacity = limit.map_or(capacity, |(limit, _)| limit);

        let subtract = |lhs, rhs: &hir::Expression| binary(Nir::Sub, lhs, rhs.clone());
        let mut parts = vec![array, add(start, low.clone()), subtract(end, &low)];
        if result.basic() != GoType::String {
            parts.push(subtract(capacity, &low));
        }
        let parts = parts.into_iter().map(|part| self.keep(part, &mut output));
        let parts = parts.collect();
        let parts = Self::bundle(output, parts);
        Ok(self.operand_at(position, result, parts))
    }

    // Composite literals

    pub(crate) fn array_length(&mut self, length: &ast::Expression) -> Result<i64> {
        let position = length.position;
        let operand = self.expression(length)?;
        if !operand.is_constant() {
            return position.semantic("array length must be constant");
        }
        match self.bound_of(operand)?.constant {
            Some(length) => Ok(length),
            None => position.semantic("array length must be constant"),
        }
    }

    pub(crate) fn composite(
        &mut self,
        position: Position,
        ty: &ast::Type,
        elements: &[ast::Element],
    ) -> Result<Operand> {
        let ty = if let ast::TypeKind::Array(None, element) = &ty.kind {
            // The length follows from the elements.
            let element = self.ty(element)?;
            let mut length = 0;
            let mut index = 0;
            for source in elements {
                if let Some(key) = &source.key {
                    index = self.literal_index(key)?;
                }
                index += 1;
                length = length.max(index);
            }
            self.array_type(ty.position, element, length)?
        } else {
            self.ty(ty)?
        };
        self.composite_value(position, ty, elements)
    }

    /// The index in front of an element.
    fn literal_index(&mut self, key: &ElementValue) -> Result<i64> {
        match key {
            ElementValue::Expression(key) => self.array_length(key),
            ElementValue::Elements(position, _) => {
                position.semantic("index must be a constant integer")
            }
        }
    }

    /// Checks an element of a composite literal. Its type can be left out if it is one itself.
    pub(crate) fn literal_value(
        &mut self,
        source: &ElementValue,
        ty: GoType,
        context: &str,
    ) -> Result<Operand> {
        match source {
            ElementValue::Expression(value) => {
                let value = self.expression(value)?;
                self.assignable(value, ty, context)
            }
            ElementValue::Elements(position, elements) => self.nested(*position, |checker| {
                // `&` can be left out along with the type.
                let Some(target) = checker.types.target(ty) else {
                    return checker.composite_value(*position, ty, elements);
                };
                let value = checker.composite_value(*position, target, elements)?;
                let pointer = checker.new_pointer(*position, value);
                Ok(Operand { ty, ..pointer })
            }),
        }
    }

    fn composite_value(
        &mut self,
        position: Position,
        ty: GoType,
        elements: &[ast::Element],
    ) -> Result<Operand> {
        if self.types.fields(ty).is_some() {
            return self.structure_literal(position, ty, elements);
        }
        if self.types.entry(ty).is_some() {
            return self.map_literal(position, ty, elements);
        }
        let element = self.types.element(ty);
        let Some(element) = element.filter(|_| ty.basic() != GoType::String) else {
            let ty = self.types.name(ty);
            let message = format!("invalid composite literal type {ty}");
            return position.semantic(message);
        };
        let limit = self.types.length(ty);
        let mut values = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut next = 0;
        let mut length = 0;
        for source in elements {
            if let Some(key) = &source.key {
                next = self.literal_index(key)?;
            }
            let value = self.literal_value(&source.value, element, "array or slice literal")?;
            let position = value.position;
            if limit.is_some_and(|limit| next >= limit) {
                return position.semantic(format!("index {next} out of bounds"));
            }
            if !seen.insert(next) {
                let message = format!("duplicate index {next} in array or slice literal");
                return position.semantic(message);
            }
            if next >= MAXIMUM_LITERAL {
                return position.unsupported("composite literals this large");
            }
            values.push((next, value));
            next += 1;
            length = length.max(next);
        }
        let length = limit.unwrap_or(length);
        let parts = self.new_list(ty, element, length, values);
        Ok(self.operand_at(position, ty, parts))
    }

    /// Checks `type{field: value}` or `type{value}` for a structure.
    fn structure_literal(
        &mut self,
        position: Position,
        ty: GoType,
        elements: &[ast::Element],
    ) -> Result<Operand> {
        let fields = self.types.fields(ty).unwrap_or_default().to_vec();
        let shown = self.types.name(ty);
        let has_keys = elements
            .first()
            .is_some_and(|element| element.key.is_some());
        let mut output = Vec::new();
        let mut values: Vec<Option<Vec<hir::Expression>>> = vec![None; fields.len()];
        for (index, element) in elements.iter().enumerate() {
            let ElementValue::Expression(source) = &element.value else {
                return position.semantic("missing type in composite literal");
            };
            if element.key.is_some() != has_keys {
                let message = "mixture of field:value and value elements in struct literal";
                return source.position.semantic(message);
            }
            let index = match &element.key {
                None => index,
                Some(key) => {
                    let ElementValue::Expression(key) = key else {
                        return position.semantic("invalid field name in struct literal");
                    };
                    let ast::ExpressionKind::Name(name) = &key.kind else {
                        return key
                            .position
                            .semantic("invalid field name in struct literal");
                    };
                    let found = fields.iter().position(|field| field.name == *name);
                    let Some(found) = found.filter(|_| name != "_") else {
                        let message =
                            format!("unknown field {name} in struct literal of type {shown}");
                        return key.position.semantic(message);
                    };
                    if values[found].is_some() {
                        let message = format!("duplicate field name {name} in struct literal");
                        return key.position.semantic(message);
                    }
                    found
                }
            };
            let Some(field) = fields.get(index) else {
                let message = format!("too many values in struct literal of type {shown}");
                return source.position.semantic(message);
            };
            let value = self.expression(source)?;
            let value = self.assignable(value, field.ty, "struct literal")?;
            values[index] = Some(self.detach(value, &mut output));
        }
        if !has_keys && !elements.is_empty() && elements.len() < fields.len() {
            let message = format!("too few values in struct literal of type {shown}");
            return position.semantic(message);
        }
        let mut parts = Vec::new();
        for (field, value) in fields.iter().zip(values) {
            parts.extend(match value {
                Some(value) => value,
                None => {
                    let zero = self.zero(field.ty);
                    self.settle(zero, &mut output)
                }
            });
        }
        if fields.is_empty() {
            parts = self.zero(ty);
        }
        let parts = Self::bundle(output, parts);
        Ok(self.operand_at(position, ty, parts))
    }

    /// Creates a slice or array with some values.
    pub(crate) fn new_list(
        &mut self,
        ty: GoType,
        element: GoType,
        length: i64,
        values: Vec<(i64, Operand)>,
    ) -> Vec<hir::Expression> {
        let mut output = Vec::new();
        let array = self.new_array(element, int(length));
        let array = self.keep(array, &mut output);
        if let Some(bytes) = constant_bytes(element, &values) {
            let source = self.types.array_of(element);
            let source = make(Type::Ref(source), ExpressionKind::DataArray(source, bytes));
            let source = self.keep(source, &mut output);
            let count = int(values.len() as i64);
            let target = (array.clone(), int(0));
            self.move_elements(element, target, (source, int(0)), count, &mut output);
        } else {
            for (index, value) in values {
                let parts = self.by_value(value);
                let place = (array.clone(), int(index));
                self.store_element(place, element, parts, true, &mut output);
            }
        }
        let parts = match self.types.length(ty) {
            Some(_) => vec![array],
            None => vec![array, int(0), int(length), int(length)],
        };
        Self::bundle(output, parts)
    }

    // Functions of the language

    /// Calls a function of the language. `copy` is the only one that can be a statement.
    pub(crate) fn builtin(
        &mut self,
        position: Position,
        builtin: Builtin,
        arguments: &[ast::Expression],
        is_spread: bool,
    ) -> Result<Operand> {
        if is_spread && builtin != Builtin::Append {
            return position.semantic("invalid operation: invalid use of ...");
        }
        match (builtin, arguments) {
            (Builtin::Append, [_, ..]) => self.append(position, arguments, is_spread),
            (Builtin::Make, [ty, ..]) if arguments.len() <= 3 => {
                self.make_slice(position, ty, &arguments[1..])
            }
            (Builtin::Copy, [target, source]) => self.copy(position, target, source),
            (Builtin::Length | Builtin::Capacity, [list]) => self.length(position, builtin, list),
            (Builtin::New, [value]) => {
                let value = match self.as_type(value)? {
                    Some(ty) => {
                        let parts = self.zero(ty);
                        self.operand_at(position, ty, parts)
                    }
                    None => {
                        let value = self.expression(value)?;
                        self.stored(value)?
                    }
                };
                Ok(self.new_pointer(position, value))
            }
            (Builtin::Recover, []) => self.recover(position),
            (Builtin::Delete | Builtin::Clear | Builtin::Close, _) => {
                position.semantic("a call without a value is used as value")
            }
            (Builtin::Panic, _) => position.semantic("a call without a value is used as value"),
            _ => position.semantic("wrong number of arguments in call"),
        }
    }

    fn length(
        &mut self,
        position: Position,
        builtin: Builtin,
        source: &ast::Expression,
    ) -> Result<Operand> {
        let list = self.expression(source)?;
        // The length of an array is known even if the pointer to it is `nil`.
        let target = self.types.target(list.ty);
        let target = target.filter(|&target| self.types.length(target).is_some());
        let ty = target.unwrap_or(list.ty);
        if self.types.entry(ty).is_some() && builtin == Builtin::Length {
            return self.map_length(position, list);
        }
        if let Some((element, _)) = self.types.channel(ty) {
            let is_length = builtin == Builtin::Length;
            return self.channel_size(position, list, element, is_length);
        }
        if matches!(ty, GoType::Parameter(_)) && self.types.element(ty).is_none() {
            let has_length = |ty: GoType| {
                let is_text = ty.basic() == GoType::String;
                self.types.element(ty).is_some() && !(is_text && builtin == Builtin::Capacity)
                    || self.types.entry(ty).is_some() && builtin == Builtin::Length
                    || self.types.channel(ty).is_some()
            };
            if self.types.all(ty, has_length) {
                return Ok(self.open_result(position, GoType::Int));
            }
        }
        let is_defined = match ty.basic() {
            GoType::String => builtin == Builtin::Length,
            _ => self.types.element(ty).is_some(),
        };
        if !is_defined {
            let ty = self.types.name(ty);
            let message = format!("invalid argument of type {ty} for len or cap");
            return position.semantic(message);
        }
        let number =
            |number: i64| Operand::constant(position, GoType::Int, Value::Number(number.into()));
        if let OperandKind::Constant(Value::Text(text)) = &list.kind {
            return Ok(number(text.len() as i64));
        }
        let known = self.types.length(ty);
        if let Some(length) = known
            && !self.has_calls(source)
        {
            return Ok(number(length));
        }
        let mut output = Vec::new();
        let parts = self.parts_of(list);
        let mut parts = self.settle(parts, &mut output);
        let length = match known {
            Some(length) => int(length),
            None => parts.swap_remove(if builtin == Builtin::Length { 2 } else { 3 }),
        };
        let length = with_statements(output, length);
        Ok(Operand::value(position, GoType::Int, length))
    }

    /// Whether evaluating an expression calls functions, so that its length is not constant.
    fn has_calls(&mut self, source: &ast::Expression) -> bool {
        use ast::ExpressionKind::{
            Address, Assert, Binary, Call, Composite, Dereference, Function, Group, Index,
            Instance, Literal, Name, Select, Slice, Type, Unary,
        };
        match &source.kind {
            Name(_) | Literal(_) | Type(_) | Function(_) => false,
            ast::ExpressionKind::Receive(_) => true,
            Group(inner)
            | Unary(_, inner)
            | Select(inner, _)
            | Address(inner)
            | Assert(inner, _)
            | Dereference(inner)
            | Instance(inner, _) => self.has_calls(inner),
            Binary(_, lhs, rhs) | Index(lhs, rhs) => self.has_calls(lhs) || self.has_calls(rhs),
            Slice(list, bounds) => {
                self.has_calls(list) || bounds.iter().flatten().any(|bound| self.has_calls(bound))
            }
            Composite(_, elements) => elements.iter().any(|element| self.element_calls(element)),
            Call(callee, arguments, _) => {
                let is_constant = match &callee.kind {
                    Type(_) => true,
                    Name(name) => matches!(
                        self.lookup(name),
                        Some(
                            Entity::Type(_)
                                | Entity::PackageType(_)
                                | Entity::Builtin(Builtin::Length | Builtin::Capacity)
                        )
                    ),
                    _ => false,
                };
                !is_constant || arguments.iter().any(|argument| self.has_calls(argument))
            }
        }
    }

    fn element_calls(&mut self, element: &ast::Element) -> bool {
        match &element.value {
            ElementValue::Expression(value) => self.has_calls(value),
            ElementValue::Elements(_, elements) => {
                elements.iter().any(|element| self.element_calls(element))
            }
        }
    }

    fn make_slice(
        &mut self,
        position: Position,
        ty: &ast::Expression,
        sizes: &[ast::Expression],
    ) -> Result<Operand> {
        let source = ty;
        let ty = match (self.as_type(source)?, &source.kind) {
            (Some(ty), _) => ty,
            (None, ast::ExpressionKind::Name(name)) => {
                return match self.lookup(name) {
                    Some(_) => source.position.semantic(format!("{name} is not a type")),
                    None => self.unknown(name, source.position),
                };
            }
            _ => {
                return source
                    .position
                    .semantic("the first argument of make must be a type");
            }
        };
        if self.types.entry(ty).is_some() {
            let size = match sizes {
                [] => int(0),
                [size] => self.bound(size)?.value,
                _ => return position.semantic("make of a map needs at most a size"),
            };
            let parts = self.new_map(position, ty, size)?;
            return Ok(self.operand_at(position, ty, parts));
        }
        if self.types.channel(ty).is_some() {
            let size = match sizes {
                [] => int(0),
                [size] => self.bound(size)?.value,
                _ => return position.semantic("make of a channel needs at most a size"),
            };
            return self.new_channel(position, ty, size);
        }
        let (GoType::Slice(_), Some(element)) = (self.types.underlying(ty), self.types.element(ty))
        else {
            let ty = self.types.name(ty);
            return position.semantic(format!("cannot make a value of type {ty}"));
        };
        let Some(length) = sizes.first() else {
            return position.semantic("make of a slice needs a length");
        };
        let mut output = Vec::new();
        let first = self.bound(length)?;
        let length = self.keep(first.value, &mut output);
        let mut capacity = length.clone();
        if let Some(source) = sizes.get(1) {
            let second = self.bound(source)?;
            if let (Some(length), Some(capacity)) = (first.constant, second.constant)
                && length > capacity
            {
                return position.semantic("length and capacity swapped");
            }
            capacity = self.keep(second.value, &mut output);
        }
        let size = int(self.types.go_size(element));
        let arguments = vec![length.clone(), capacity.clone(), size];
        output.push(self.check_make(position, arguments));
        let array = self.new_array(element, capacity.clone());
        let array = self.keep(array, &mut output);
        let parts = Self::bundle(output, vec![array, int(0), length, capacity]);
        Ok(self.operand_at(position, ty, parts))
    }

    fn copy(
        &mut self,
        position: Position,
        target: &ast::Expression,
        source: &ast::Expression,
    ) -> Result<Operand> {
        let target = self.expression(target)?;
        let source = self.expression(source)?;
        let element = self.types.element(target.ty);
        let is_text = |element: GoType| element.basic() == GoType::Uint8;
        let is_valid = matches!(self.types.underlying(target.ty), GoType::Slice(_))
            && (self.types.underlying(target.ty) == self.types.underlying(source.ty)
                || (source.ty.basic() == GoType::String && element.is_some_and(is_text)));
        let Some(element) = element.filter(|_| is_valid) else {
            let (target, source) = (self.types.name(target.ty), self.types.name(source.ty));
            return position.semantic(format!("cannot copy a value of type {source} to {target}"));
        };
        let mut output = Vec::new();
        let (target_ty, source_ty) = (target.ty, source.ty);
        let target = self.parts_of(target);
        let target = self.settle(target, &mut output);
        let source = self.parts_of(source);
        let source = self.settle(source, &mut output);
        let (target, target_start, target_length) = self.extent(target_ty, target);
        let (source, source_start, source_length) = self.extent(source_ty, source);
        let is_less = compare(
            IntPredicate::Slt,
            target_length.clone(),
            source_length.clone(),
        );
        let count = ExpressionKind::Conditional(
            Box::new(is_less),
            Box::new(target_length),
            Box::new(source_length),
        );
        let count = self.keep(make(Type::I64, count), &mut output);
        self.move_elements(
            element,
            (target, target_start),
            (source, source_start),
            count.clone(),
            &mut output,
        );
        let count = with_statements(output, count);
        Ok(Operand::value(position, GoType::Int, count))
    }

    fn append(
        &mut self,
        position: Position,
        arguments: &[ast::Expression],
        is_spread: bool,
    ) -> Result<Operand> {
        let mut values = self.operands(arguments)?.into_iter();
        let Some(list) = values.next() else {
            return position.semantic("not enough arguments in call");
        };
        let ty = list.ty;
        let (GoType::Slice(_), Some(element)) = (self.types.underlying(ty), self.types.element(ty))
        else {
            let ty = self.types.name(ty);
            return position.semantic(format!("cannot append to a value of type {ty}"));
        };
        let mut output = Vec::new();
        let list = self.parts_of(list);
        let list = self.settle(list, &mut output);
        if is_spread {
            let (Some(source), None) = (values.next(), values.next()) else {
                return position.semantic("can only use ... with one argument in append");
            };
            let is_text = source.ty.basic() == GoType::String;
            let is_same = self.types.underlying(source.ty) == self.types.underlying(ty);
            let source = if is_text && element.basic() == GoType::Uint8 || is_same {
                source
            } else {
                self.assignable(source, ty, "append")?
            };
            let source_ty = source.ty;
            let source = self.parts_of(source);
            let source = self.settle(source, &mut output);
            let (source, start, count) = self.extent(source_ty, source);
            let old_length = list[2].clone();
            let list = self.grow(ty, element, list, count.clone(), &mut output);
            let target = (list[0].clone(), add(list[1].clone(), old_length));
            self.move_elements(element, target, (source, start), count, &mut output);
            let parts = Self::bundle(output, list);
            return Ok(self.operand_at(position, ty, parts));
        }
        let mut kept = Vec::new();
        for value in values {
            let value = self.assignable(value, element, "append")?;
            kept.push(self.detach(value, &mut output));
        }
        if kept.is_empty() {
            let parts = Self::bundle(output, list);
            return Ok(self.operand_at(position, ty, parts));
        }
        let old_length = list[2].clone();
        let count = int(kept.len() as i64);
        let list = self.grow(ty, element, list, count, &mut output);
        let end = add(list[1].clone(), old_length);
        let end = self.keep(end, &mut output);
        for (index, parts) in kept.into_iter().enumerate() {
            let place = (list[0].clone(), add(end.clone(), int(index as i64)));
            self.store_element(place, element, parts, false, &mut output);
        }
        let parts = Self::bundle(output, list);
        Ok(self.operand_at(position, ty, parts))
    }

    /// Returns a slice that has room for more elements after those that it has.
    fn grow(
        &mut self,
        ty: GoType,
        element: GoType,
        list: Vec<hir::Expression>,
        count: hir::Expression,
        output: &mut Vec<hir::Statement>,
    ) -> Vec<hir::Expression> {
        let mut old = list.into_iter();
        let mut next = || old.next().unwrap_or_else(|| int(0));
        let [array, start, length, capacity] = [next(), next(), next(), next()];
        let new_length = self.keep(add(length.clone(), count), output);
        let types = self.types.parts(ty);
        let [new_array, new_start, new_capacity] = [
            (array.clone(), types[0]),
            (start.clone(), Type::I64),
            (capacity.clone(), Type::I64),
        ]
        .map(|(value, ty)| {
            let id = self.temporary(ty);
            output.push(hir::Statement::Declare(id, Some(value)));
            (id, local(id, ty))
        });
        let has_pointers = self.types.has_pointers(element);
        let grown = ExpressionKind::RuntimeCall(
            &runtime::GO_GROW,
            vec![
                capacity.clone(),
                new_length.clone(),
                int(self.types.go_size(element)),
                constant(Constant::I32(has_pointers.into())),
            ],
        );
        let created = self.new_array(element, new_capacity.1.clone());
        let mut body = vec![
            assign(new_capacity.0, make(Type::I64, grown)),
            assign(new_array.0, created),
            assign(new_start.0, int(0)),
        ];
        self.move_elements(
            element,
            (new_array.1.clone(), int(0)),
            (array, start),
            length,
            &mut body,
        );
        output.push(hir::Statement::If {
            condition: compare(IntPredicate::Sgt, new_length.clone(), capacity),
            then_body: body,
            else_body: Vec::new(),
        });
        vec![new_array.1, new_start.1, new_length, new_capacity.1]
    }

    // Operators and conversions

    /// Joins or compares strings.
    pub(crate) fn text_binary(
        &mut self,
        position: Position,
        op: BinaryOp,
        lhs: Operand,
        rhs: Operand,
    ) -> Operand {
        let ty = lhs.ty;
        let mut output = Vec::new();
        let lhs = self.parts_of(lhs);
        let lhs = self.settle(lhs, &mut output);
        let rhs = self.parts_of(rhs);
        let rhs = self.settle(rhs, &mut output);
        if op == BinaryOp::Add {
            let [first, second] = [lhs, rhs].map(|text| self.extent(GoType::String, text));
            let length = add(first.2.clone(), second.2.clone());
            let length = self.keep(length, &mut output);
            let array = self.new_array(GoType::Uint8, length.clone());
            let array = self.keep(array, &mut output);
            let mut start = int(0);
            for (source, source_start, count) in [first, second] {
                let target = (array.clone(), start);
                start = count.clone();
                let source = (source, source_start);
                self.move_elements(GoType::Uint8, target, source, count, &mut output);
            }
            let parts = Self::bundle(output, vec![array, int(0), length]);
            return self.operand_at(position, ty, parts);
        }
        let same_length = compare(IntPredicate::Eq, lhs[2].clone(), rhs[2].clone());
        let arguments = lhs.into_iter().chain(rhs).collect();
        let order = ExpressionKind::RuntimeCall(&runtime::COMPARE_BYTES, arguments);
        let order = make(Type::I32, order);
        let compared = |predicate| compare(predicate, order, constant(Constant::I32(0)));
        let value = match op {
            BinaryOp::Equal | BinaryOp::NotEqual => {
                let same_bytes = compared(IntPredicate::Eq);
                let kind = ExpressionKind::And(Box::new(same_length), Box::new(same_bytes));
                let is_equal = make(Type::Bool, kind);
                if op == BinaryOp::Equal {
                    is_equal
                } else {
                    let truth = constant(Constant::Bool(true));
                    binary(Nir::Xor, is_equal, truth)
                }
            }
            BinaryOp::Less => compared(IntPredicate::Slt),
            BinaryOp::LessOrEqual => compared(IntPredicate::Sle),
            BinaryOp::Greater => compared(IntPredicate::Sgt),
            _ => compared(IntPredicate::Sge),
        };
        Operand::value(
            position,
            GoType::UntypedBool,
            with_statements(output, value),
        )
    }

    /// Compares arrays or structures.
    pub(crate) fn array_binary(
        &mut self,
        position: Position,
        op: BinaryOp,
        lhs: Operand,
        rhs: Operand,
    ) -> Operand {
        let helper = self.helper(Helper::Equal(lhs.ty));
        let mut arguments = self.parts_of(lhs);
        arguments.extend(self.parts_of(rhs));
        self.compare_with(position, op, helper, arguments)
    }

    fn compare_with(
        &self,
        position: Position,
        op: BinaryOp,
        helper: hir::FunctionIndex,
        arguments: Vec<hir::Expression>,
    ) -> Operand {
        let mut value = make(Type::Bool, ExpressionKind::Call(helper, arguments));
        if op == BinaryOp::NotEqual {
            value = binary(Nir::Xor, value, constant(Constant::Bool(true)));
        }
        Operand::value(position, GoType::UntypedBool, value)
    }

    /// Compares elements of a type that has `==`, or joins strings.
    pub(crate) fn typed_binary(
        &mut self,
        op: BinaryOp,
        ty: GoType,
        lhs: Operand,
        rhs: Operand,
    ) -> Operand {
        match self.types.underlying(ty) {
            GoType::String => self.text_binary(Position::LIBRARY, op, lhs, rhs),
            GoType::Array(_) | GoType::Structure(_) => {
                self.array_binary(Position::LIBRARY, op, lhs, rhs)
            }
            GoType::Interface(_) => {
                let mut arguments = self.parts_of(lhs);
                arguments.extend(self.parts_of(rhs));
                let helper = self.helper(Helper::SameInterface);
                self.compare_with(Position::LIBRARY, op, helper, arguments)
            }
            GoType::Pointer(_) | GoType::Channel(_) => {
                let target = self.types.target(ty).unwrap_or(ty);
                let mut arguments = self.parts_of(lhs);
                arguments.extend(self.parts_of(rhs));
                if target == ty || self.types.is_compound(target) {
                    // Both are references to the object itself.
                    let predicate = if op == BinaryOp::Equal {
                        IntPredicate::Eq
                    } else {
                        IntPredicate::Ne
                    };
                    let rhs = arguments.pop().unwrap_or_else(|| int(0));
                    let lhs = arguments.pop().unwrap_or_else(|| int(0));
                    let value = compare(predicate, lhs, rhs);
                    return Operand::value(Position::LIBRARY, GoType::UntypedBool, value);
                }
                let helper = self.helper(Helper::SamePointer(self.types.underlying(target)));
                self.compare_with(Position::LIBRARY, op, helper, arguments)
            }
            _ => {
                let (lhs, rhs) = (value_of(lhs), value_of(rhs));
                let value = crate::values::binary_value(self, Position::LIBRARY, op, ty, lhs, rhs);
                Operand::value(Position::LIBRARY, GoType::UntypedBool, value)
            }
        }
    }

    /// Converts between strings, slices and numbers, or returns `None` if there is no such
    /// conversion.
    pub(crate) fn list_conversion(
        &mut self,
        position: Position,
        operand: Operand,
        ty: GoType,
    ) -> Result<Option<Operand>> {
        let from = operand.ty;
        let elements = |checker: &Self, ty| match checker.types.underlying(ty) {
            GoType::Slice(_) => checker.types.element(ty).map(GoType::basic),
            _ => None,
        };
        if let (OperandKind::Constant(Value::Text(text)), Some(element)) =
            (&operand.kind, elements(self, ty))
        {
            // Go gives these slices no more capacity than they need.
            let numbers: Vec<i64> = match element {
                GoType::Uint8 => text.iter().map(|&byte| byte.into()).collect(),
                GoType::Int32 => runes(text),
                _ => return Ok(None),
            };
            let length = numbers.len() as i64;
            let numbers = numbers
                .into_iter()
                .map(|number| Operand::constant(position, element, Value::Number(number.into())));
            let parts = self.new_list(ty, element, length, (0..).zip(numbers).collect());
            return Ok(Some(self.operand_at(position, ty, parts)));
        }
        let library = match (from.basic(), ty.basic()) {
            (from, GoType::String) if from.is_integer() => {
                if let OperandKind::Constant(Value::Number(number)) = &operand.kind {
                    let character = u32::try_from(number.low_bits()).ok();
                    let character = character.filter(|_| number.bits() < 32);
                    let character = character.and_then(char::from_u32);
                    let character = character.unwrap_or(char::REPLACEMENT_CHARACTER);
                    let text = Value::Text(character.to_string().into_bytes());
                    return Ok(Some(Operand::constant(position, ty, text)));
                }
                "textOfRune"
            }
            (_, GoType::String) if elements(self, from) == Some(GoType::Int32) => "textOfRunes",
            (GoType::String, _) if elements(self, ty) == Some(GoType::Int32) => "runesOf",
            (_, GoType::String) if elements(self, from) == Some(GoType::Uint8) => {
                return Ok(Some(self.copy_bytes(position, operand, ty)));
            }
            (GoType::String, _) if elements(self, ty) == Some(GoType::Uint8) => {
                return Ok(Some(self.copy_bytes(position, operand, ty)));
            }
            (GoType::Nil, _) if self.types.has_nil(ty) => {
                return self.assignable(operand, ty, "conversion").map(Some);
            }
            _ => return Ok(None),
        };
        let argument = if from.is_integer() {
            let ty = if from.is_untyped() { GoType::Int } else { from };
            let operand = self.assignable(operand, ty, "conversion")?;
            vec![crate::values::cast(value_of(operand), ty, GoType::Int64)]
        } else {
            self.parts_of(operand)
        };
        let function = self.library_function(library)?;
        let call = self.invoke(position, function, argument);
        let types = self.functions[function].results.clone();
        let mut results = self.results(position, &types, call);
        Ok(results.pop().map(|result| Operand { ty, ..result }))
    }

    /// Converts between strings and slices of bytes, which do not share memory.
    fn copy_bytes(&mut self, position: Position, operand: Operand, ty: GoType) -> Operand {
        let mut output = Vec::new();
        let from = operand.ty;
        let parts = self.parts_of(operand);
        let parts = self.settle(parts, &mut output);
        let (source, start, length) = self.extent(from, parts);
        let is_text = ty.basic() == GoType::String;
        let capacity = if is_text {
            length.clone()
        } else {
            let arguments = vec![int(0), length.clone(), int(1), constant(Constant::I32(0))];
            let grown = ExpressionKind::RuntimeCall(&runtime::GO_GROW, arguments);
            self.keep(make(Type::I64, grown), &mut output)
        };
        let array = self.new_array(GoType::Uint8, capacity.clone());
        let array = self.keep(array, &mut output);
        let target = (array.clone(), int(0));
        self.move_elements(
            GoType::Uint8,
            target,
            (source, start),
            length.clone(),
            &mut output,
        );
        let mut parts = vec![array, int(0), length];
        if !is_text {
            parts.push(capacity);
        }
        let parts = Self::bundle(output, parts);
        self.operand_at(position, ty, parts)
    }

    /// Decodes the character of a string at a position. Returns it and the position after it.
    pub(crate) fn decode(
        &mut self,
        text: &[hir::Expression],
        position: hir::Expression,
        output: &mut Vec<hir::Statement>,
    ) -> (hir::Expression, hir::Expression) {
        let start = &text[1];
        let arguments = vec![
            text[0].clone(),
            add(start.clone(), position.clone()),
            add(start.clone(), text[2].clone()),
        ];
        let decoded = ExpressionKind::RuntimeCall(&runtime::GO_DECODE, arguments);
        let decoded = self.keep(make(Type::I64, decoded), output);
        let character = ExpressionKind::Convert(ConvertOp::Trunc, Box::new(decoded.clone()));
        let character = self.keep(make(Type::I32, character), output);
        let length = binary(Nir::LShr, decoded, int(32));
        (character, add(position, length))
    }
}

/// Returns the characters of a string, with U+FFFD for each invalid byte.
fn runes(text: &[u8]) -> Vec<i64> {
    let mut runes = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let (valid, others) = match std::str::from_utf8(rest) {
            Ok(valid) => (valid, &[][..]),
            Err(error) => {
                let (valid, others) = rest.split_at(error.valid_up_to());
                (std::str::from_utf8(valid).unwrap_or_default(), others)
            }
        };
        runes.extend(
            valid
                .chars()
                .map(|character| i64::from(u32::from(character))),
        );
        if !others.is_empty() {
            runes.push(0xfffd);
        }
        rest = others.get(1..).unwrap_or_default();
    }
    runes
}

/// Ends the program if an index or bound is not within a limit. For an index, it must be less.
pub(crate) fn check_bound(
    checker: &Checker<'_>,
    position: Position,
    problem: i32,
    (value, is_unsigned): (&hir::Expression, bool),
    limit: &hir::Expression,
    output: &mut Vec<hir::Statement>,
) {
    let predicate = if problem == runtime::GO_INDEX {
        IntPredicate::Uge
    } else {
        IntPredicate::Ugt
    };
    let arguments = vec![
        constant(Constant::I32(problem)),
        value.clone(),
        limit.clone(),
        constant(Constant::I32(is_unsigned.into())),
    ];
    output.push(hir::Statement::If {
        // Negative numbers are large ones here.
        condition: compare(predicate, value.clone(), limit.clone()),
        then_body: checker.panic_bounds(position, arguments),
        else_body: Vec::new(),
    });
}

/// Returns the bytes of an array with these elements if they are constant numbers, one after
/// the other, and there are enough of them.
fn constant_bytes(element: GoType, values: &[(i64, Operand)]) -> Option<Vec<u8>> {
    if !element.is_numeric() || values.len() < MINIMUM_COPIED {
        return None;
    }
    let mut bytes = Vec::new();
    for (expected, (index, value)) in values.iter().enumerate() {
        let OperandKind::Constant(Value::Number(number)) = &value.kind else {
            return None;
        };
        if *index != expected as i64 {
            return None;
        }
        push_number(&mut bytes, element, number);
    }
    Some(bytes)
}

fn push_number(bytes: &mut Vec<u8>, ty: GoType, number: &Number) {
    match ty.constant(number) {
        Constant::I8(value) => bytes.extend(value.to_le_bytes()),
        Constant::I16(value) => bytes.extend(value.to_le_bytes()),
        Constant::I32(value) => bytes.extend(value.to_le_bytes()),
        Constant::I64(value) => bytes.extend(value.to_le_bytes()),
        Constant::F32(value) => bytes.extend(value.to_le_bytes()),
        Constant::F64(value) => bytes.extend(value.to_le_bytes()),
        Constant::Bool(_) | Constant::NullPtr | Constant::NullRef(_) => {}
    }
}

pub(crate) fn field_index(field: usize) -> FieldIndex {
    FieldIndex::from_raw(u32::try_from(field).unwrap_or(u32::MAX))
}

/// The value of a variable of HIR before anything is assigned.
pub(crate) const fn zero_constant(ty: Type) -> Constant {
    match ty {
        Type::Bool => Constant::Bool(false),
        Type::I8 => Constant::I8(0),
        Type::I16 => Constant::I16(0),
        Type::I32 => Constant::I32(0),
        Type::I64 => Constant::I64(0),
        Type::F32 => Constant::F32(0.0),
        Type::F64 => Constant::F64(0.0),
        Type::Ptr => Constant::NullPtr,
        Type::Ref(heap_type) => Constant::NullRef(heap_type),
    }
}

/// Creates an expression without a place in the source code.
pub(crate) fn make(ty: Type, kind: ExpressionKind) -> hir::Expression {
    hir::Expression {
        ty: Some(ty),
        kind,
        location: None,
    }
}

/// Creates a statement from a call that returns nothing.
pub(crate) fn statement(call: ExpressionKind) -> hir::Statement {
    hir::Statement::Expression(hir::Expression {
        ty: None,
        kind: call,
        location: None,
    })
}

fn is_constant(value: &hir::Expression) -> bool {
    matches!(value.kind, ExpressionKind::Constant(_))
}

/// The index of the type of an object, which must not be null.
pub(crate) fn type_of(object: hir::Expression) -> hir::Expression {
    make(Type::I32, ExpressionKind::TypeOf(Box::new(object)))
}

pub(crate) fn type_index(object: HeapTypeId) -> hir::Expression {
    make(Type::I32, ExpressionKind::TypeIndex(object))
}

pub(crate) fn int(value: i64) -> hir::Expression {
    constant(Constant::I64(value))
}

pub(crate) fn null(ty: Type) -> hir::Expression {
    constant(zero_constant(ty))
}

pub(crate) fn local(id: LocalId, ty: Type) -> hir::Expression {
    make(ty, ExpressionKind::Local(id))
}

/// Adds integers, unless one is known to be 0.
pub(crate) fn add(lhs: hir::Expression, rhs: hir::Expression) -> hir::Expression {
    let known = |value: &hir::Expression| match value.kind {
        ExpressionKind::Constant(Constant::I64(value)) => Some(value),
        _ => None,
    };
    match (known(&lhs), known(&rhs)) {
        (Some(0), _) => rhs,
        (_, Some(0)) => lhs,
        (Some(lhs), Some(rhs)) => int(lhs.wrapping_add(rhs)),
        _ => binary(Nir::Add, lhs, rhs),
    }
}

pub(crate) fn compare(
    predicate: IntPredicate,
    lhs: hir::Expression,
    rhs: hir::Expression,
) -> hir::Expression {
    make(
        Type::Bool,
        ExpressionKind::CompareInt(predicate, Box::new(lhs), Box::new(rhs)),
    )
}

/// Runs statements before evaluating an expression.
pub(crate) fn with_statements(
    statements: Vec<hir::Statement>,
    value: hir::Expression,
) -> hir::Expression {
    if statements.is_empty() {
        return value;
    }
    hir::Expression {
        ty: value.ty,
        location: value.location,
        kind: ExpressionKind::Sequence(statements, Box::new(value)),
    }
}
