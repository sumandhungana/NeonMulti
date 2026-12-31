//! Checks patterns: `instanceof`, and `switch` with types, records, conditions and `null`.

use neon_hir::{self as hir, LocalId, LoopId};
use neon_nir::{Constant, IntPredicate, Type};

use crate::ast::{Binding, Case, Expression, ExpressionKind, Literal, Pattern, Switch, TypeName};
use crate::calls::Given;
use crate::check::{MethodChecker, Receiver, Result};
use crate::classes::ClassIndex;
use crate::error::Position;
use crate::generics::{Context, Side};
use crate::statements::{State, TargetKind, hoist, is_testable, merge};
use crate::types::{ClassType, JavaType, intern_types};
use crate::values::{compare, convert, expression, string};

/// The most combinations that are tried to find out whether patterns cover all values.
const MAXIMUM_STEPS: usize = 100_000;

/// Whether a switch needs more than a comparison of its value to constants.
pub(crate) fn has_patterns(switch: &Switch) -> bool {
    let has_null = |case: &Case| case.labels.iter().any(is_null);
    let mut cases = switch.cases.iter();
    cases.any(|case| !case.patterns.is_empty() || has_null(case))
}

fn is_null(label: &Expression) -> bool {
    matches!(label.kind, ExpressionKind::Literal(Literal::Null))
}

fn boolean(kind: hir::ExpressionKind) -> hir::Expression {
    expression(Type::Bool, kind)
}

fn always() -> hir::Expression {
    boolean(hir::ExpressionKind::Constant(Constant::Bool(true)))
}

fn is_always(value: &hir::Expression) -> bool {
    value.kind == hir::ExpressionKind::Constant(Constant::Bool(true))
}

fn and(lhs: hir::Expression, rhs: hir::Expression) -> hir::Expression {
    if is_always(&lhs) {
        rhs
    } else {
        boolean(hir::ExpressionKind::And(Box::new(lhs), Box::new(rhs)))
    }
}

fn number(value: i32) -> hir::Expression {
    let kind = hir::ExpressionKind::Constant(Constant::I32(value));
    expression(Type::I32, kind)
}

/// What a case demands of one value.
#[derive(Clone, Copy)]
enum Cell<'a> {
    Any,
    Pattern(&'a Pattern),
    /// The constant of an enum with this number.
    Constant(i32),
}

impl<'c, 'a> MethodChecker<'c, 'a> {
    /// Checks `instanceof`. Returns the variables that are assigned if it is true.
    pub(crate) fn instance_of(
        &mut self,
        position: Position,
        value: &'a Expression,
        pattern: &'a Pattern,
    ) -> Result<(hir::Expression, Vec<LocalId>)> {
        let (from, value) = self.expression(value)?;
        let mut variables = Vec::new();
        if let Pattern::Type {
            ty: Some(name),
            binding: None,
        } = pattern
        {
            let to = self.tested_type(from, name, position)?;
            let kind = hir::ExpressionKind::InstanceOf(to.heap_type(), Box::new(value));
            return Ok((boolean(kind), variables));
        }
        if !from.is_reference() {
            return position.semantic(format!("a value of type {from} is not an object"));
        }
        let mut statements = Vec::new();
        let value = self.hold(from, value, &mut statements);
        let test = self.pattern(position, (from, value), pattern, false, &mut variables)?;
        let kind = hir::ExpressionKind::Sequence(statements, Box::new(test));
        Ok((boolean(kind), variables))
    }

    /// Resolves the type that a value is tested for.
    fn tested_type(&self, from: JavaType, name: &TypeName, position: Position) -> Result<JavaType> {
        let to = self.resolve(name)?;
        if !from.can_be(to) {
            return position.semantic(format!("a value of type {from} cannot be a {to}"));
        }
        if !is_testable(from, to) {
            return position.semantic(format!(
                "a value of type {from} cannot safely be tested for {to}"
            ));
        }
        Ok(to)
    }

    /// Creates the test whether a value, which is held by a variable, matches a pattern. If it is
    /// true, it has assigned the `variables`. Within a record, a type that suits all values also
    /// matches null.
    fn pattern(
        &mut self,
        position: Position,
        (from, value): (JavaType, hir::Expression),
        pattern: &'a Pattern,
        is_component: bool,
        variables: &mut Vec<LocalId>,
    ) -> Result<hir::Expression> {
        match pattern {
            Pattern::Type { ty, binding } => {
                let to = match ty {
                    None => from,
                    Some(name) => {
                        let position = name.position;
                        let to = self.resolve(name)?;
                        if from != to && !(from.is_reference() && to.is_reference()) {
                            return position.semantic(format!(
                                "a value of type {from} cannot match a pattern of type {to}"
                            ));
                        }
                        if from == to {
                            to
                        } else {
                            self.tested_type(from, name, position)?
                        }
                    }
                };
                let test = if is_component && from.widens_to(to) {
                    always()
                } else {
                    let kind =
                        hir::ExpressionKind::InstanceOf(to.heap_type(), Box::new(value.clone()));
                    boolean(kind)
                };
                let Some(binding) = binding else {
                    return Ok(test);
                };
                let assigned = self.bind(binding, (from, value), to, variables)?;
                Ok(and(test, assigned))
            }
            Pattern::Record {
                position: start,
                ty: name,
                components,
            } => self.record_pattern(
                *start,
                position,
                (from, value),
                (name, components),
                variables,
            ),
        }
    }

    /// Assigns a value to the variable of a pattern, as an expression that is true.
    fn bind(
        &mut self,
        binding: &'a Binding,
        (from, value): (JavaType, hir::Expression),
        to: JavaType,
        variables: &mut Vec<LocalId>,
    ) -> Result<hir::Expression> {
        if variables
            .iter()
            .any(|local| self.hir_locals[local.0].name == binding.name)
        {
            return binding
                .position
                .semantic(format!("variable `{}` is already defined", binding.name));
        }
        let local = self.declare(&binding.name, binding.position, to, binding.is_final)?;
        self.mark_pattern_variable(local);
        self.pattern_variables.push(local);
        variables.push(local);
        let converted = Box::new(convert(value, from, to));
        let assignment = hir::ExpressionKind::Assign(local, converted);
        let assignment = hir::Statement::Expression(expression(to.nir(), assignment));
        let kind = hir::ExpressionKind::Sequence(vec![assignment], Box::new(always()));
        Ok(boolean(kind))
    }

    fn record_pattern(
        &mut self,
        start: Position,
        position: Position,
        (from, value): (JavaType, hir::Expression),
        (name, patterns): (&'a TypeName, &'a [Pattern]),
        variables: &mut Vec<LocalId>,
    ) -> Result<hir::Expression> {
        let to = self.record_type(from, name)?;
        let Some((class, record)) = self.record_of(to) else {
            return start.semantic(format!("{to} is not a record"));
        };
        if !from.is_reference() || !from.can_be(to) {
            return position.semantic(format!("a value of type {from} cannot be a {to}"));
        }
        if name.arguments.is_some() && !is_testable(from, to) {
            return position.semantic(format!(
                "a value of type {from} cannot safely be tested for {to}"
            ));
        }
        if record.len() != patterns.len() {
            return start.semantic(format!(
                "the record `{}` has {} components, not {}",
                self.classes.list[class.0].name,
                record.len(),
                patterns.len()
            ));
        }
        let kind = hir::ExpressionKind::InstanceOf(to.heap_type(), Box::new(value.clone()));
        let test = boolean(kind);
        let object = convert(value, from, to);
        // Each component is read only after those before it matched.
        let mut steps = Vec::new();
        for (name, pattern) in record.into_iter().zip(patterns) {
            let given = Given::Values(Vec::new(), Vec::new());
            let receiver = Receiver::Object(object.clone());
            let call = (name, &[][..], given);
            let (ty, component) = self.invoke(start, to, receiver, call, Context::Unknown)?;
            let Some(ty) = ty else {
                return start.unsupported("this component");
            };
            let mut statements = Vec::new();
            let component = self.hold(ty, component, &mut statements);
            let test = self.pattern(start, (ty, component), pattern, true, variables)?;
            steps.push((statements, test));
        }
        let components = steps
            .into_iter()
            .rev()
            .fold(always(), |rest, (statements, test)| {
                let both = if is_always(&rest) {
                    test
                } else {
                    and(test, rest)
                };
                boolean(hir::ExpressionKind::Sequence(statements, Box::new(both)))
            });
        Ok(and(test, components))
    }

    /// The class of a record and the names of its components.
    fn record_of(&self, ty: JavaType) -> Option<(ClassIndex, Vec<&'a str>)> {
        let JavaType::Class(class) = ty else {
            return None;
        };
        let class = ClassIndex(class.index as usize);
        let record = self.classes.list[class.0].source.record()?;
        let names = record.components.iter();
        Some((class, names.map(|component| &*component.name).collect()))
    }

    /// The type of a record in a pattern, whose type arguments follow from those of the value if
    /// they are not given.
    fn record_type(&self, from: JavaType, name: &TypeName) -> Result<JavaType> {
        let ty = self.resolve(name)?;
        match ty {
            JavaType::Class(class) if name.arguments.is_none() => {
                Ok(self.inferred(from, ClassIndex(class.index as usize)))
            }
            _ => Ok(ty),
        }
    }

    /// The type of the objects of a class among those of another type.
    fn inferred(&self, from: JavaType, class: ClassIndex) -> JavaType {
        let own = self.classes.class_type(class);
        let JavaType::Class(own_class) = own else {
            return own;
        };
        let known = match from {
            JavaType::Class(from) => own
                .as_super(from.index)
                .map(|found| (found.arguments, from.arguments)),
            _ => None,
        };
        let (names, values) = known.unwrap_or_default();
        let arguments = own_class.arguments.iter().map(|parameter| {
            let mut pairs = names.iter().zip(values);
            let found = pairs.find(|(name, _)| *name == parameter);
            found.map_or(JavaType::any(), |(_, &value)| value)
        });
        JavaType::Class(ClassType {
            arguments: intern_types(&arguments.collect::<Vec<_>>()),
            ..own_class
        })
    }

    /// Checks the cases of a switch with patterns or `null`. They are tried in order, and the
    /// number of the first that matches decides where to continue.
    pub(crate) fn pattern_cases(
        &mut self,
        position: Position,
        switch: &'a Switch,
        id: LoopId,
        (ty, value): (JavaType, hir::Expression),
    ) -> Result<(Vec<hir::Statement>, State)> {
        if !ty.is_reference() {
            return switch.value.position.semantic(format!(
                "a value of type {ty} cannot be compared to patterns or `null`"
            ));
        }
        let is_expression = self
            .targets
            .last()
            .is_some_and(|target| matches!(target.kind, TargetKind::SwitchExpression(_)));
        let mut declarations = Vec::new();
        let value = self.hold(ty, value, &mut declarations);
        let selected = self.new_local("case", JavaType::Int, false);
        let selection = || expression(Type::I32, hir::ExpressionKind::Local(selected));
        let select = |index: i32| {
            let kind = hir::ExpressionKind::Assign(selected, Box::new(number(index)));
            hir::Statement::Expression(expression(Type::I32, kind))
        };
        declarations.push(hir::Statement::Declare(selected, Some(number(-1))));

        // Only `case null` matches null.
        let is_null_case = |case: &Case| case.labels.iter().any(is_null);
        let null_cases: Vec<_> = (0..).zip(&switch.cases).collect();
        let mut null_cases = null_cases
            .into_iter()
            .filter(|(_, case)| is_null_case(case));
        let null_case = null_cases.next();
        if let Some((_, case)) = null_cases.next() {
            return case
                .position
                .semantic("there is already a case for this value");
        }
        if let Some((index, _)) = null_case {
            let null = expression(
                ty.nir(),
                hir::ExpressionKind::Constant(Constant::NullRef(ty.heap_type())),
            );
            declarations.push(hir::Statement::If {
                condition: compare(IntPredicate::Eq, value.clone(), null),
                then_body: vec![select(index)],
                else_body: Vec::new(),
            });
        } else {
            declarations.push(self.check_null(&value)?);
        }

        let before = self.state.take();
        let outer = self.scope.len();
        let mut covering: Vec<JavaType> = Vec::new();
        let mut rows = Vec::new();
        let mut seen = Vec::new();
        let mut texts = Vec::new();
        let mut hoisted = Vec::new();
        let mut cases = Vec::new();
        let mut has_default = false;
        for (index, case) in (0..).zip(&switch.cases) {
            if case.is_default && std::mem::replace(&mut has_default, true) {
                return case.position.semantic("there is already a `default` case");
            }
            let previous = self.state.take();
            self.state = before.clone();
            let mark = self.scope.len();
            let mut tests = Vec::new();
            for label in case.labels.iter().filter(|label| !is_null(label)) {
                if covering.iter().any(|&other| ty.erased().widens_to(other)) {
                    return label.position.semantic(DOMINATED);
                }
                let (test, constant) = self.constant_test(label, (ty, &value), &mut texts)?;
                if seen.contains(&constant) {
                    return label
                        .position
                        .semantic("there is already a case for this value");
                }
                self.state.clone_from(&before);
                seen.push(constant);
                if let Constant::I32(number) = constant {
                    rows.push(vec![Cell::Constant(number)]);
                }
                tests.push(test);
            }
            let mut variables = Vec::new();
            for pattern in &case.patterns {
                if has_default {
                    return case
                        .position
                        .semantic("a pattern after `default` can never match");
                }
                let tested = self.pattern_type(ty, pattern)?.erased();
                if covering.iter().any(|&other| tested.widens_to(other)) {
                    return case.position.semantic(DOMINATED);
                }
                let operand = (ty, value.clone());
                let test = self.pattern(case.position, operand, pattern, false, &mut variables)?;
                tests.push(test);
            }
            if case.patterns.len() > 1 && !variables.is_empty() {
                return case
                    .position
                    .semantic("a case with several patterns cannot have variables");
            }
            let bound = self.scope.len();
            for &local in &variables {
                self.assign(local);
            }
            let test = tests
                .into_iter()
                .reduce(|lhs, rhs| boolean(hir::ExpressionKind::Or(Box::new(lhs), Box::new(rhs))));
            let mut is_certain = true;
            if let Some(mut test) = test {
                if let Some(guard) = &case.guard {
                    let (condition, if_true, _) = self.condition(guard)?;
                    if condition.kind == hir::ExpressionKind::Constant(Constant::Bool(false)) {
                        return guard.position.semantic("this condition is never true");
                    }
                    self.state = if_true;
                    is_certain = is_always(&condition);
                    test = and(test, condition);
                }
                let is_open = compare(IntPredicate::Eq, selection(), number(-1));
                declarations.push(hir::Statement::If {
                    condition: and(is_open, test),
                    then_body: vec![select(index)],
                    else_body: Vec::new(),
                });
            }
            if is_certain {
                for pattern in &case.patterns {
                    rows.push(vec![Cell::Pattern(pattern)]);
                    if let Pattern::Type { ty: Some(name), .. } = pattern {
                        covering.push(self.resolve(name)?.erased());
                    }
                }
            }

            if !variables.is_empty() && previous.is_some() {
                return case
                    .position
                    .semantic("the previous case must not continue into one with variables");
            }
            self.state = merge(self.state.take(), previous);
            let mut body = Vec::new();
            for statement in &case.body {
                body.extend(self.statement(statement)?);
                if self.has_failed && self.state.is_none() {
                    break;
                }
            }
            if switch.has_arrows {
                self.scope.truncate(outer);
                if self.state.is_some() {
                    self.leave_switch(is_expression, case.position)?;
                    body.push(hir::Statement::Break(id));
                }
            } else {
                // Other variables stay visible in the cases below.
                self.scope.drain(mark..bound);
                hoist(&mut body, &mut hoisted);
            }
            cases.push(hir::Case {
                labels: vec![Constant::I32(index)],
                is_default: case.is_default,
                body,
            });
        }
        if self.state.is_some()
            && let Some(last) = switch.cases.last()
        {
            self.leave_switch(is_expression, last.position)?;
            // Another case can follow, which is not in the source.
            if let Some(case) = cases.last_mut() {
                case.body.push(hir::Statement::Break(id));
            }
        }
        self.scope.truncate(outer);
        if has_default {
            if covering.iter().any(|&other| ty.erased().widens_to(other)) {
                return position
                    .semantic("`default` can never match after a pattern for all values");
            }
        } else {
            let mut steps = MAXIMUM_STEPS;
            if !self.covers(&[ty], &rows, &mut steps)? {
                return position.semantic(if steps == 0 {
                    "this switch needs a `default` case, since its patterns are too complex"
                } else {
                    "this switch does not cover all possible values; it needs a `default` case"
                });
            }
            // A record within another one can be null where a pattern needs it.
            let call = self.library_call("$Throw", "noMatch", &[], Vec::new());
            cases.push(hir::Case {
                labels: Vec::new(),
                is_default: true,
                body: vec![
                    hir::Statement::Expression(call),
                    hir::Statement::Unreachable,
                ],
            });
        }
        declarations.extend(hoisted);
        declarations.push(hir::Statement::Switch(hir::Switch {
            id,
            value: selection(),
            cases,
        }));
        // One of the cases always runs.
        Ok((declarations, None))
    }

    /// Compares the value of a switch, which is not null, to a constant. Also returns what tells
    /// that apart from the others.
    fn constant_test(
        &mut self,
        label: &'a Expression,
        (ty, value): (JavaType, &hir::Expression),
        texts: &mut Vec<Vec<u16>>,
    ) -> Result<(hir::Expression, Constant)> {
        if let Some(class) = self.classes.enumeration(ty) {
            let constant = self.constant_label(label, class)?;
            let Constant::I32(ordinal) = constant else {
                return label.position.unsupported("this case label");
            };
            let own = self.ordinal(ty, value.clone())?;
            return Ok((compare(IntPredicate::Eq, own, number(ordinal)), constant));
        }
        if ty == JavaType::String {
            let (constant, text) = self.label(label, ty, texts.len())?;
            let Some(text) = text else {
                return label.position.semantic("case labels must be constant");
            };
            if texts.contains(&text) {
                return label
                    .position
                    .semantic("there is already a case for this value");
            }
            let arguments = vec![value.clone(), string(&text)];
            texts.push(text);
            let test = self.library_call("$String", "same", &[JavaType::String; 2], arguments);
            return Ok((test, constant));
        }
        let (primitive, value) = self.unbox((ty, value.clone()));
        if !primitive.is_integral() || primitive == JavaType::Long {
            return label.position.semantic(format!(
                "a value of type {ty} cannot be compared to a constant"
            ));
        }
        let (constant, _) = self.label(label, primitive, 0)?;
        let Constant::I32(number_value) = constant else {
            return label.position.unsupported("this case label");
        };
        let value = convert(value, primitive, JavaType::Int);
        let test = compare(IntPredicate::Eq, value, number(number_value));
        Ok((test, constant))
    }

    fn pattern_type(&self, from: JavaType, pattern: &Pattern) -> Result<JavaType> {
        match pattern {
            Pattern::Type { ty: None, .. } => Ok(from),
            Pattern::Type { ty: Some(name), .. } => self.resolve(name),
            Pattern::Record { ty, .. } => self.record_type(from, ty),
        }
    }

    /// Whether at least one of the rows matches, whatever the values of these types are. Each row
    /// has a cell for each type.
    fn covers(
        &self,
        types: &[JavaType],
        rows: &[Vec<Cell<'a>>],
        steps: &mut usize,
    ) -> Result<bool> {
        let Some((&first, rest)) = types.split_first() else {
            return Ok(!rows.is_empty());
        };
        if rows.is_empty() || *steps == 0 {
            return Ok(false);
        }
        *steps -= 1;
        let mut matching = Vec::new();
        for row in rows {
            let matches_all = match row[0] {
                Cell::Any | Cell::Pattern(Pattern::Type { ty: None, .. }) => true,
                Cell::Pattern(Pattern::Type { ty: Some(name), .. }) => {
                    let ty = self.resolve(name)?;
                    first == ty || first.is_reference() && first.erased().widens_to(ty.erased())
                }
                Cell::Pattern(Pattern::Record { .. }) | Cell::Constant(_) => false,
            };
            matching.push(matches_all);
        }
        let all = rows.iter().zip(&matching);
        let all: Vec<_> = all
            .filter(|(_, matches_all)| **matches_all)
            .map(|(row, _)| row[1..].to_vec())
            .collect();
        if self.covers(rest, &all, steps)? {
            return Ok(true);
        }
        let JavaType::Class(class) = (match first {
            JavaType::Class(_) => first,
            _ => first.erased(),
        }) else {
            return Ok(false);
        };
        let first = JavaType::Class(class);
        let index = ClassIndex(class.index as usize);
        if self.classes.enumeration(first).is_some() {
            let has = |number| {
                let mut cells = rows.iter().map(|row| row[0]);
                cells.any(|cell| matches!(cell, Cell::Constant(other) if other == number))
            };
            return Ok(rest.is_empty() && self.constants(index).all(|(_, number)| has(number)));
        }
        let source = self.classes.list[index.0].source;
        if source.is_sealed && source.is_abstract {
            for permitted in self.classes.permitted(index) {
                // With other type arguments, no object of the class can be here.
                let own = self.classes.class_type(permitted).as_super(class.index);
                if !own.is_some_and(|own| JavaType::Class(own).can_be(first)) {
                    continue;
                }
                let mut types = types.to_vec();
                types[0] = self.inferred(first, permitted);
                if !self.covers(&types, rows, steps)? {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        let Some((_, names)) = self.record_of(first) else {
            return Ok(false);
        };
        let info = &self.classes.list[index.0];
        let parameters = info.parameters.iter().zip(class.arguments);
        let map: Vec<_> = parameters
            .filter_map(|(parameter, &argument)| match parameter {
                JavaType::Variable(variable) => Some((variable.id, argument)),
                _ => None,
            })
            .collect();
        let mut types: Vec<_> = names
            .iter()
            .filter_map(|name| {
                let mut fields = info.fields.iter();
                let field = fields.find(|field| field.source.name == *name)?;
                Some(field.ty.substitute(&map, Side::Out))
            })
            .collect();
        types.extend(rest);
        let mut inner = Vec::new();
        for (row, matches_all) in rows.iter().zip(matching) {
            let mut cells = match row[0] {
                _ if matches_all => vec![Cell::Any; names.len()],
                Cell::Pattern(Pattern::Record { ty, components, .. }) => {
                    let ty = self.record_type(first, ty)?;
                    if self.record_of(ty).is_none_or(|(other, _)| other != index) {
                        continue;
                    }
                    components.iter().map(Cell::Pattern).collect()
                }
                _ => continue,
            };
            cells.extend(&row[1..]);
            inner.push(cells);
        }
        self.covers(&types, &inner, steps)
    }
}

const DOMINATED: &str = "a case above already matches all of these values";
