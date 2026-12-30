//! The tree-walking evaluator.
//!
//! # Frames
//!
//! Local values live in one value stack shared by every call. A call's frame is
//! `stack[base..base + frame_size]`: arguments are evaluated straight onto the top of the stack,
//! so they already sit where the callee's frame starts.
//!
//! # Tail calls
//!
//! [`Interp::eval_tail`] evaluates an expression in tail position. A call there is not
//! performed: it comes back as [`Flow::Call`], and [`Interp::invoke`] (the only place that runs
//! function bodies) moves the arguments down to its own frame and loops. So tail calls, through
//! function values and between different functions too, never grow the Rust stack.
//!
//! A call anywhere else goes through [`Interp::call_non_tail`], which counts depth and aborts
//! with "stack overflow" past [`RunOptions::max_depth`](crate::RunOptions). Every non-tail call
//! uses a bounded amount of Rust stack: a few small frames of `eval` per nested expression.
//!
//! # `?`
//!
//! An early return travels up as [`Ctrl::Return`] and is turned into the result by `invoke`,
//! the boundary of the current function (lambdas are functions too).

use std::rc::Rc;

use inflexible_syntax::Span;
use num_bigint::BigInt;
use num_traits::Zero;

use crate::fatal::Fatal;
use crate::host::Host;
use crate::ir::{
    self, Binary, BinaryOp, Call, Callee, ConstId, Expr, FunctionId, Literal, Match, ModuleId,
    Part, Pattern, Program, Rest, TypeModule,
};
use crate::native::{Context, NativeConstant, NativeFunction, NativeModule};
use crate::stdlib;
use crate::value::{Closure, Data, Function, Value};

/// Why evaluation stopped before producing a value.
pub(crate) enum Ctrl {
    /// `?` met a failure: the current function returns this value.
    Return(Value),
    Fatal(Box<Fatal>),
}

type R<T> = Result<T, Ctrl>;

/// The result of an expression in tail position.
enum Flow {
    Value(Value),
    /// A call to a function of the program, still to be performed. Its arguments are at
    /// `stack[args_at..]`.
    Call(Pending),
}

struct Pending {
    function: FunctionId,
    captured: Option<Rc<[Value]>>,
    args_at: usize,
    span: Span,
}

/// The module whose functions are the methods of a receiver.
enum Methods {
    Native(&'static NativeModule),
    Project(ModuleId),
}

/// What a call expression calls.
enum Target {
    Function(FunctionId, Option<Rc<[Value]>>),
    Native(&'static NativeFunction),
}

/// Runtime form of a constructor: shared names, and the value itself when it has no fields.
struct RuntimeCtor {
    type_name: Rc<str>,
    name: Rc<str>,
    field_names: Rc<[Rc<str>]>,
    nullary: Option<Value>,
}

enum ConstState {
    Pending,
    InProgress,
    Done(Value),
}

pub(crate) struct Interp<'p, 'h> {
    program: &'p Program,
    host: &'h mut dyn Host,
    max_depth: usize,
    depth: usize,
    stack: Vec<Value>,
    /// Start of the current frame.
    base: usize,
    /// Module of the running function, for error locations.
    module: ModuleId,
    literals: Vec<Value>,
    handles: Vec<Rc<ir::Function>>,
    function_values: Vec<Option<Value>>,
    ctors: Vec<RuntimeCtor>,
    constants: Vec<ConstState>,
    no_captures: Rc<[Value]>,
    truth: [Value; 2],
}

/// Placeholder for frame slots not written yet (cheap: no allocation).
const EMPTY: Value = Value::Float(0.0);

impl<'p, 'h> Interp<'p, 'h> {
    pub(crate) fn new(program: &'p Program, host: &'h mut dyn Host, max_depth: usize) -> Self {
        let literals = program
            .literals
            .iter()
            .map(|literal| match literal {
                Literal::Int(n) => Value::int(n.clone()),
                Literal::Float(x) => Value::Float(*x),
                Literal::String(text) => Value::string(text.as_str()),
            })
            .collect();
        let handles = (0..program.functions.len())
            .map(|id| {
                Rc::new(ir::Function {
                    id: id as FunctionId,
                })
            })
            .collect();
        let ctors = program
            .constructors
            .iter()
            .map(|ctor| {
                let type_name: Rc<str> = ctor.type_name.as_str().into();
                let name: Rc<str> = ctor.name.as_str().into();
                let field_names: Rc<[Rc<str>]> =
                    ctor.fields.iter().map(|f| Rc::from(f.as_str())).collect();
                let nullary = ctor.fields.is_empty().then(|| {
                    Value::Data(Rc::new(Data {
                        type_name: type_name.clone(),
                        constructor: name.clone(),
                        fields: Vec::new(),
                        field_names: field_names.clone(),
                    }))
                });
                RuntimeCtor {
                    type_name,
                    name,
                    field_names,
                    nullary,
                }
            })
            .collect();
        Self {
            program,
            host,
            max_depth,
            depth: 0,
            stack: Vec::new(),
            base: 0,
            module: program.entry,
            literals,
            handles,
            function_values: vec![None; program.functions.len()],
            ctors,
            constants: program
                .constants
                .iter()
                .map(|_| ConstState::Pending)
                .collect(),
            no_captures: Rc::from(Vec::new()),
            truth: [Value::bool(false), Value::bool(true)],
        }
    }

    /// Calls a top-level function with `args` (the entry point of a run).
    pub(crate) fn call_top_level(
        &mut self,
        function: FunctionId,
        args: Vec<Value>,
    ) -> Result<Value, Fatal> {
        let def = &self.program.functions[function as usize];
        if args.len() != def.arity as usize {
            return Err(arity_error(&def.name, def.arity as usize, args.len())
                .at(self.program.module_path(def.module), def.span));
        }
        self.module = def.module;
        let args_at = self.stack.len();
        self.stack.extend(args);
        self.call_non_tail(Pending {
            function,
            captured: None,
            args_at,
            span: def.span,
        })
        .map_err(|ctrl| match ctrl {
            Ctrl::Fatal(fatal) => *fatal,
            Ctrl::Return(_) => Fatal::type_error("`?` escaped its function"),
        })
    }

    // ----- Errors ---------------------------------------------------------------------------

    fn module_path(&self) -> &'p str {
        self.program.module_path(self.module)
    }

    #[cold]
    #[inline(never)]
    fn located(&self, fatal: Fatal, span: Span) -> Ctrl {
        Ctrl::Fatal(Box::new(fatal.at(self.module_path(), span)))
    }

    fn fail<T>(&self, fatal: Fatal, span: Span) -> R<T> {
        Err(self.located(fatal, span))
    }

    // ----- Calls ----------------------------------------------------------------------------

    /// Performs a call outside tail position: counts depth.
    #[inline(never)]
    fn call_non_tail(&mut self, pending: Pending) -> R<Value> {
        if self.depth >= self.max_depth {
            return self.fail(Fatal::new("stack overflow"), pending.span);
        }
        self.depth += 1;
        let result = self.invoke(pending.function, pending.captured, pending.args_at);
        self.depth -= 1;
        result.map_err(Ctrl::Fatal)
    }

    /// Runs a function whose arguments are at `stack[base..]`, and every function it calls in
    /// tail position, in a loop.
    fn invoke(
        &mut self,
        mut function: FunctionId,
        mut captured: Option<Rc<[Value]>>,
        base: usize,
    ) -> Result<Value, Box<Fatal>> {
        let program = self.program;
        let saved = (self.base, self.module);
        let result = loop {
            let def = &program.functions[function as usize];
            self.enter(def, captured.take(), base);
            match self.eval_tail(&def.body) {
                Ok(Flow::Value(value)) | Err(Ctrl::Return(value)) => break Ok(value),
                Err(Ctrl::Fatal(fatal)) => break Err(fatal),
                Ok(Flow::Call(next)) => {
                    self.stack.drain(base..next.args_at);
                    function = next.function;
                    captured = next.captured;
                }
            }
        };
        self.stack.truncate(base);
        (self.base, self.module) = saved;
        result
    }

    /// Sets up the frame of `def` at `base`, where its arguments already are.
    #[inline(never)]
    fn enter(&mut self, def: &ir::FunctionDef, captured: Option<Rc<[Value]>>, base: usize) {
        self.stack.resize(base + def.frame_size as usize, EMPTY);
        if let Some(values) = captured {
            for (slot, value) in def.capture_slots.iter().zip(values.iter()) {
                self.stack[base + *slot as usize] = value.clone();
            }
        }
        self.base = base;
        self.module = def.module;
    }

    #[inline(never)]
    fn eval_call(&mut self, call: &'p Call) -> R<Flow> {
        let mut args: &'p [Expr] = &call.args;
        let mut method = None;
        let mut receiver = None;
        let target = match &call.callee {
            Callee::Function(id) => Target::Function(*id, None),
            Callee::Native(id) => Target::Native(stdlib::function(*id)),
            Callee::Value(expr) => {
                let value = self.eval(expr)?;
                match function_target(&value) {
                    Some(target) => target,
                    None => return self.fail(not_callable(&value), call.span),
                }
            }
            Callee::Method(name) => {
                let value = self.eval(&args[0])?;
                args = &args[1..];
                match self.method_target(value, name) {
                    Ok((target, value)) => {
                        if value.is_some() {
                            method = Some(name.as_str());
                            receiver = value;
                        }
                        target
                    }
                    Err(fatal) => return self.fail(fatal, call.span),
                }
            }
        };
        let args_at = self.stack.len();
        if let Some(value) = receiver {
            self.stack.push(value);
        }
        for arg in args {
            let value = self.eval(arg)?;
            self.stack.push(value);
        }
        let count = self.stack.len() - args_at;
        match target {
            Target::Native(native) => {
                if count != native.arity {
                    let fatal = match method {
                        Some(name) => method_arity_error(name, native.arity, count),
                        None => native_arity_error(native, count),
                    };
                    return self.fail(fatal, call.span);
                }
                let args = self.stack.split_off(args_at);
                match (native.function)(self, args) {
                    Ok(value) => Ok(Flow::Value(value)),
                    Err(fatal) => self.fail(fatal, call.span),
                }
            }
            Target::Function(function, captured) => {
                let def = &self.program.functions[function as usize];
                if count != def.arity as usize {
                    let fatal = match method {
                        Some(name) => method_arity_error(name, def.arity as usize, count),
                        None => arity_error(&def.name, def.arity as usize, count),
                    };
                    return self.fail(fatal, call.span);
                }
                Ok(Flow::Call(Pending {
                    function,
                    captured,
                    args_at,
                    span: call.span,
                }))
            }
        }
    }

    /// What `receiver.name(...)` calls (decision 0015): a function stored in the receiver's
    /// field `name` (called without the receiver), or else the method `name` of the module of
    /// the receiver's type (called with the receiver first, returned alongside).
    #[inline(never)]
    fn method_target(&self, receiver: Value, name: &str) -> Result<(Target, Option<Value>), Fatal> {
        if let Value::Data(data) = &receiver
            && let Some(field) = data.field(name)
        {
            return match function_target(field) {
                Some(target) => Ok((target, None)),
                None => Err(not_callable(field)),
            };
        }
        let module = match &receiver {
            Value::Int(_) => Some(Methods::Native(&stdlib::int::MODULE)),
            Value::Float(_) => Some(Methods::Native(&stdlib::float::MODULE)),
            Value::String(_) => Some(Methods::Native(&stdlib::string::MODULE)),
            Value::List(_) => Some(Methods::Native(&stdlib::list::MODULE)),
            Value::Dict(_) => Some(Methods::Native(&stdlib::dict::MODULE)),
            Value::Set(_) => Some(Methods::Native(&stdlib::set::MODULE)),
            Value::Data(data) => match self.program.type_modules.get(&*data.type_name) {
                Some(TypeModule::Native(id)) => {
                    Some(Methods::Native(stdlib::MODULES[*id as usize]))
                }
                Some(TypeModule::Project(id)) => Some(Methods::Project(*id)),
                None => None,
            },
            Value::Function(_) => None,
        };
        let target = match module {
            Some(Methods::Native(module)) => module
                .function(name)
                .filter(|function| function.method)
                .map(Target::Native),
            Some(Methods::Project(id)) => {
                let module = &self.program.modules[id as usize];
                match module.functions.get(name) {
                    Some(&function) if self.program.functions[function as usize].method => {
                        if id != self.module && !module.public.contains(name) {
                            return Err(Fatal::type_error(format!(
                                "method `{name}` is private to module `{}`",
                                module.path
                            )));
                        }
                        Some(Target::Function(function, None))
                    }
                    _ => None,
                }
            }
            None => None,
        };
        match target {
            Some(target) => Ok((target, Some(receiver))),
            None => Err(Fatal::type_error(format!(
                "a value of type {} has no method `{name}`",
                receiver.type_name()
            ))),
        }
    }

    /// A function value: closures for top-level functions are created once per run.
    #[inline(never)]
    fn function_value(&mut self, id: FunctionId) -> R<Value> {
        if let Some(value) = &self.function_values[id as usize] {
            return Ok(value.clone());
        }
        let value = Value::Function(Rc::new(Function::Closure(Closure {
            code: self.handles[id as usize].clone(),
            captured: self.no_captures.clone(),
        })));
        self.function_values[id as usize] = Some(value.clone());
        Ok(value)
    }

    // ----- Expressions ----------------------------------------------------------------------

    /// Evaluates an expression in tail position. Arms and block results are followed in a
    /// loop, so nested `match`es add no Rust frames.
    // Explicit matches instead of `?` here and in `binary`: unoptimized builds keep fewer
    // temporaries, and these frames are part of almost every recursive call.
    #[allow(clippy::question_mark)]
    fn eval_tail(&mut self, mut expr: &'p Expr) -> R<Flow> {
        loop {
            match expr {
                Expr::Call(call) => return self.eval_call(call),
                Expr::Match(m) => match self.select_arm(m) {
                    Ok(body) => expr = body,
                    Err(ctrl) => return Err(ctrl),
                },
                Expr::Block(block) => {
                    if let Err(ctrl) = self.run_lines(&block.lines) {
                        return Err(ctrl);
                    }
                    expr = &block.result;
                }
                other => return self.eval_value(other),
            }
        }
    }

    /// Evaluates an expression outside tail position. Every case with more than a line of work
    /// lives in its own function, so this frame (repeated once per nested expression) stays
    /// small.
    fn eval(&mut self, expr: &'p Expr) -> R<Value> {
        match expr {
            Expr::Literal(id) => Ok(self.literals[*id as usize].clone()),
            Expr::Local(slot) => Ok(self.stack[self.base + *slot as usize].clone()),
            Expr::Call(_) | Expr::Match(_) | Expr::Block(_) => self.eval_nested(expr),
            Expr::Function(id) => self.function_value(*id),
            Expr::Native(id) => native_value(stdlib::function(*id)),
            Expr::Constant(id, span) => self.constant(*id, *span),
            Expr::NativeConstant(id) => native_constant(stdlib::constant(*id)),
            Expr::Construct(construct) => self.construct(construct),
            Expr::Update(update) => self.update(update),
            Expr::List(list) => self.list(list),
            Expr::Lambda(lambda) => self.lambda(lambda),
            Expr::Field(field) => self.field(field),
            Expr::Try(unary) => self.try_(unary),
            Expr::Not(unary) => self.not(unary),
            Expr::Negate(unary) => self.negate(unary),
            Expr::Binary(binary) => self.binary(binary),
            Expr::And(binary) => self.logic(binary, false),
            Expr::Or(binary) => self.logic(binary, true),
            Expr::Interpolation(interpolation) => self.interpolation(interpolation),
        }
    }

    /// An expression in tail position that is not a call, `match` or block.
    #[inline(never)]
    fn eval_value(&mut self, expr: &'p Expr) -> R<Flow> {
        match self.eval(expr) {
            Ok(value) => Ok(Flow::Value(value)),
            Err(ctrl) => Err(ctrl),
        }
    }

    /// A call, `match` or block outside tail position: a pending call is performed here.
    #[inline(never)]
    fn eval_nested(&mut self, expr: &'p Expr) -> R<Value> {
        match self.eval_tail(expr) {
            Ok(Flow::Value(value)) => Ok(value),
            Ok(Flow::Call(pending)) => self.call_non_tail(pending),
            Err(ctrl) => Err(ctrl),
        }
    }

    #[inline(never)]
    fn not(&mut self, unary: &'p ir::Unary) -> R<Value> {
        let value = self.eval(&unary.operand)?;
        match value.as_bool() {
            Ok(b) => Ok(self.truth[usize::from(!b)].clone()),
            Err(fatal) => self.fail(operand_error("not", fatal), unary.span),
        }
    }

    #[inline(never)]
    fn run_lines(&mut self, lines: &'p [ir::Line]) -> R<()> {
        for line in lines {
            match line {
                ir::Line::Let(slot, expr) => {
                    let value = self.eval(expr)?;
                    self.stack[self.base + *slot as usize] = value;
                }
                ir::Line::Expr(expr) => {
                    self.eval(expr)?;
                }
            }
        }
        Ok(())
    }

    #[inline(never)]
    fn constant(&mut self, id: ConstId, span: Span) -> R<Value> {
        let program = self.program;
        let def = &program.constants[id as usize];
        match &self.constants[id as usize] {
            ConstState::Done(value) => return Ok(value.clone()),
            ConstState::InProgress => {
                let message = format!("constant `{}` depends on itself", def.name);
                return self.fail(Fatal::type_error(message), span);
            }
            ConstState::Pending => {}
        }
        if self.depth >= self.max_depth {
            return self.fail(Fatal::new("stack overflow"), span);
        }
        self.constants[id as usize] = ConstState::InProgress;
        self.depth += 1;
        let saved = (self.base, self.module);
        let base = self.stack.len();
        self.stack.resize(base + def.frame_size as usize, EMPTY);
        self.base = base;
        self.module = def.module;
        let result = self.eval(&def.body);
        self.stack.truncate(base);
        (self.base, self.module) = saved;
        self.depth -= 1;
        match result {
            Ok(value) => {
                self.constants[id as usize] = ConstState::Done(value.clone());
                Ok(value)
            }
            Err(Ctrl::Return(_)) => self.fail(Fatal::type_error("`?` used in a constant"), span),
            Err(fatal) => Err(fatal),
        }
    }

    #[inline(never)]
    fn construct(&mut self, construct: &'p ir::Construct) -> R<Value> {
        if construct.fields.is_empty()
            && let Some(value) = &self.ctors[construct.ctor as usize].nullary
        {
            return Ok(value.clone());
        }
        let mut fields = Vec::with_capacity(construct.fields.len());
        for field in &construct.fields {
            fields.push(self.eval(field)?);
        }
        let ctor = &self.ctors[construct.ctor as usize];
        Ok(Value::Data(Rc::new(Data {
            type_name: ctor.type_name.clone(),
            constructor: ctor.name.clone(),
            fields,
            field_names: ctor.field_names.clone(),
        })))
    }

    #[inline(never)]
    fn update(&mut self, update: &'p ir::Update) -> R<Value> {
        let base = self.eval(&update.base)?;
        let ctor = &self.ctors[update.ctor as usize];
        let mut data = match &base {
            Value::Data(data)
                if data.type_name == ctor.type_name && data.constructor == ctor.name =>
            {
                Data::clone(data)
            }
            other => {
                let found = match other {
                    Value::Data(data) => format!("`{}`", data.constructor),
                    other => other.type_name(),
                };
                let message = format!("cannot copy {found} as `{}`", ctor.name);
                return self.fail(Fatal::type_error(message), update.span);
            }
        };
        for (index, expr) in &update.updates {
            data.fields[*index as usize] = self.eval(expr)?;
        }
        Ok(Value::Data(Rc::new(data)))
    }

    #[inline(never)]
    fn list(&mut self, list: &'p ir::List) -> R<Value> {
        let mut items = match &list.rest {
            Some(rest) => match self.eval(rest)? {
                Value::List(items) => items,
                other => {
                    let message = format!("`..` needs a List, found {}", other.type_name());
                    return self.fail(Fatal::type_error(message), list.rest_span);
                }
            },
            None => imbl::Vector::new(),
        };
        if list.rest.is_none() {
            for item in &list.items {
                items.push_back(self.eval(item)?);
            }
        } else {
            let mut front = Vec::with_capacity(list.items.len());
            for item in &list.items {
                front.push(self.eval(item)?);
            }
            for value in front.into_iter().rev() {
                items.push_front(value);
            }
        }
        Ok(Value::List(items))
    }

    #[inline(never)]
    fn lambda(&mut self, lambda: &'p ir::Lambda) -> R<Value> {
        let captured: Rc<[Value]> = lambda
            .captures
            .iter()
            .map(|slot| self.stack[self.base + *slot as usize].clone())
            .collect();
        Ok(Value::Function(Rc::new(Function::Closure(Closure {
            code: self.handles[lambda.function as usize].clone(),
            captured,
        }))))
    }

    #[inline(never)]
    fn field(&mut self, field: &'p ir::Field) -> R<Value> {
        let target = self.eval(&field.target)?;
        let found = match &target {
            Value::Data(data) => data.field(&field.name).cloned(),
            _ => None,
        };
        match found {
            Some(value) => Ok(value),
            None => {
                let what = match &target {
                    Value::Data(data) => format!("`{}`", data.constructor),
                    other => format!("a value of type {}", other.type_name()),
                };
                let message = format!("{what} has no field `{}`", field.name);
                self.fail(Fatal::type_error(message), field.span)
            }
        }
    }

    #[inline(never)]
    fn try_(&mut self, unary: &'p ir::Unary) -> R<Value> {
        let value = self.eval(&unary.operand)?;
        if let Value::Data(data) = &value {
            match (&*data.type_name, &*data.constructor) {
                ("Result", "Ok") | ("Option", "Some") => return Ok(data.fields[0].clone()),
                ("Result", "Err") | ("Option", "None") => return Err(Ctrl::Return(value)),
                _ => {}
            }
        }
        let message = format!(
            "`?` needs a Result or an Option, found {}",
            value.type_name()
        );
        self.fail(Fatal::type_error(message), unary.span)
    }

    #[inline(never)]
    fn negate(&mut self, unary: &'p ir::Unary) -> R<Value> {
        match self.eval(&unary.operand)? {
            Value::Int(n) => Ok(Value::int(-&*n)),
            Value::Float(x) => Ok(Value::Float(-x)),
            other => {
                let message = format!("`-` needs an Int or a Float, found {}", other.type_name());
                self.fail(Fatal::type_error(message), unary.span)
            }
        }
    }

    #[inline(never)]
    fn logic(&mut self, binary: &'p Binary, is_or: bool) -> R<Value> {
        let word = if is_or { "or" } else { "and" };
        let left = self.eval(&binary.left)?;
        let left = match left.as_bool() {
            Ok(b) => b,
            Err(fatal) => return self.fail(operand_error(word, fatal), binary.left_span),
        };
        if left == is_or {
            return Ok(self.truth[usize::from(left)].clone());
        }
        let right = self.eval(&binary.right)?;
        match right.as_bool() {
            Ok(b) => Ok(self.truth[usize::from(b)].clone()),
            Err(fatal) => self.fail(operand_error(word, fatal), binary.right_span),
        }
    }

    #[inline(never)]
    #[allow(clippy::question_mark)]
    fn binary(&mut self, binary: &'p Binary) -> R<Value> {
        let left = match self.eval(&binary.left) {
            Ok(value) => value,
            Err(ctrl) => return Err(ctrl),
        };
        let right = match self.eval(&binary.right) {
            Ok(value) => value,
            Err(ctrl) => return Err(ctrl),
        };
        self.finish_binary(binary, &left, &right)
    }

    #[inline(never)]
    fn finish_binary(&self, binary: &'p Binary, left: &Value, right: &Value) -> R<Value> {
        match binary_op(binary.op, left, right) {
            Ok(Number::Value(value)) => Ok(value),
            Ok(Number::Bool(b)) => Ok(self.truth[usize::from(b)].clone()),
            Err(fatal) => Err(self.located(*fatal, binary.span)),
        }
    }

    #[inline(never)]
    fn interpolation(&mut self, interpolation: &'p ir::Interpolation) -> R<Value> {
        let mut text = String::new();
        for part in &interpolation.parts {
            match part {
                Part::Text(literal) => text.push_str(literal),
                Part::Expr(expr, span) => match self.eval(expr)? {
                    Value::String(s) => text.push_str(&s),
                    other => {
                        let message = format!(
                            "interpolated values must be Strings, found {}",
                            other.type_name()
                        );
                        return self.fail(Fatal::type_error(message), *span);
                    }
                },
            }
        }
        Ok(Value::string(text))
    }

    // ----- Matching -------------------------------------------------------------------------

    /// Evaluates the subjects and returns the body of the first arm that matches, with its
    /// bindings written to the frame.
    #[inline(never)]
    fn select_arm(&mut self, m: &'p Match) -> R<&'p Expr> {
        let at = self.stack.len();
        for subject in &m.subjects {
            let value = self.eval(subject)?;
            self.stack.push(value);
        }
        for arm in &m.arms {
            let mut matched = true;
            for (index, pattern) in arm.patterns.iter().enumerate() {
                let value = self.stack[at + index].clone();
                match self.matches(pattern, &value) {
                    Ok(true) => {}
                    Ok(false) => {
                        matched = false;
                        break;
                    }
                    Err(fatal) => return self.fail(fatal, m.span),
                }
            }
            if matched {
                self.stack.truncate(at);
                return Ok(&arm.body);
            }
        }
        let values: Vec<String> = self.stack[at..].iter().map(short_show).collect();
        self.stack.truncate(at);
        let message = format!("no arm of this `match` matches {}", values.join(", "));
        self.fail(Fatal::type_error(message), m.span)
    }

    fn matches(&mut self, pattern: &'p Pattern, value: &Value) -> Result<bool, Fatal> {
        match pattern {
            Pattern::Wildcard => Ok(true),
            Pattern::Bind(slot) => {
                self.stack[self.base + *slot as usize] = value.clone();
                Ok(true)
            }
            Pattern::Literal(id) => {
                let literal = &self.literals[*id as usize];
                if std::mem::discriminant(literal) != std::mem::discriminant(value) {
                    return Err(Fatal::type_error(format!(
                        "a {} pattern cannot match a value of type {}",
                        literal.type_name(),
                        value.type_name()
                    )));
                }
                Ok(literal == value)
            }
            Pattern::Constructor { ctor, fields } => {
                let ctor = &self.ctors[*ctor as usize];
                let data = match value {
                    Value::Data(data) if data.type_name == ctor.type_name => data,
                    other => {
                        return Err(Fatal::type_error(format!(
                            "a `{}` pattern cannot match a value of type {}",
                            ctor.name,
                            other.type_name()
                        )));
                    }
                };
                if data.constructor != ctor.name {
                    return Ok(false);
                }
                for (index, pattern) in fields {
                    let Some(field) = data.fields.get(*index as usize) else {
                        return Err(Fatal::type_error(format!(
                            "`{}` has fewer fields than its pattern",
                            data.constructor
                        )));
                    };
                    if !self.matches(pattern, field)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Pattern::List {
                items: patterns,
                rest,
            } => {
                let Value::List(items) = value else {
                    return Err(Fatal::type_error(format!(
                        "a list pattern cannot match a value of type {}",
                        value.type_name()
                    )));
                };
                let length_ok = match rest {
                    None => items.len() == patterns.len(),
                    Some(_) => items.len() >= patterns.len(),
                };
                if !length_ok {
                    return Ok(false);
                }
                for (pattern, item) in patterns.iter().zip(items.iter()) {
                    if !self.matches(pattern, item)? {
                        return Ok(false);
                    }
                }
                if let Some(Rest::Bind(slot)) = rest {
                    self.stack[self.base + *slot as usize] =
                        Value::List(items.clone().split_off(patterns.len()));
                }
                Ok(true)
            }
        }
    }

    // ----- Native callbacks -----------------------------------------------------------------

    fn call_value(&mut self, function: &Value, args: Vec<Value>) -> Result<Value, Fatal> {
        let Some(target) = function_target(function) else {
            return Err(not_callable(function));
        };
        match target {
            Target::Native(native) => {
                if args.len() != native.arity {
                    return Err(native_arity_error(native, args.len()));
                }
                (native.function)(self, args)
            }
            Target::Function(id, captured) => {
                let def = &self.program.functions[id as usize];
                if args.len() != def.arity as usize {
                    return Err(arity_error(&def.name, def.arity as usize, args.len()));
                }
                if self.depth >= self.max_depth {
                    return Err(Fatal::new("stack overflow"));
                }
                let args_at = self.stack.len();
                self.stack.extend(args);
                self.depth += 1;
                let result = self.invoke(id, captured, args_at);
                self.depth -= 1;
                result.map_err(|fatal| *fatal)
            }
        }
    }
}

impl Context for Interp<'_, '_> {
    fn call(&mut self, function: &Value, args: Vec<Value>) -> Result<Value, Fatal> {
        self.call_value(function, args)
    }

    fn host(&mut self) -> &mut dyn Host {
        &mut *self.host
    }
}

#[inline(never)]
fn native_value(native: &'static NativeFunction) -> R<Value> {
    Ok(Value::Function(Rc::new(Function::Native(native))))
}

#[inline(never)]
fn native_constant(constant: &NativeConstant) -> R<Value> {
    Ok((constant.value)())
}

fn function_target(value: &Value) -> Option<Target> {
    match value {
        Value::Function(function) => Some(match &**function {
            Function::Native(native) => Target::Native(native),
            Function::Closure(closure) => {
                Target::Function(closure.code.id, Some(closure.captured.clone()))
            }
        }),
        _ => None,
    }
}

/// Whether two values have the same type, as far as the runtime can tell.
fn same_type(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Data(a), Value::Data(b)) => a.type_name == b.type_name,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

#[cold]
fn arity_error(name: &str, arity: usize, given: usize) -> Fatal {
    Fatal::type_error(format!(
        "`{name}` takes {}, but was called with {given}",
        plural(arity, "argument")
    ))
}

#[cold]
fn native_arity_error(native: &NativeFunction, given: usize) -> Fatal {
    arity_error(
        &format!("{}::{}", native.module, native.name),
        native.arity,
        given,
    )
}

#[cold]
fn method_arity_error(name: &str, arity: usize, given: usize) -> Fatal {
    Fatal::type_error(format!(
        "method `{name}` takes {} besides the receiver, but was called with {}",
        plural(arity - 1, "argument"),
        given - 1
    ))
}

#[cold]
fn not_callable(value: &Value) -> Fatal {
    Fatal::type_error(format!(
        "a value of type {} cannot be called",
        value.type_name()
    ))
}

#[cold]
fn operand_error(operator: &str, fatal: Fatal) -> Fatal {
    Fatal::type_error(format!("`{operator}`: {}", fatal.message))
}

fn plural(count: usize, word: &str) -> String {
    if count == 1 {
        format!("1 {word}")
    } else {
        format!("{count} {word}s")
    }
}

/// A value for an error message, cut when long.
fn short_show(value: &Value) -> String {
    let text = value.show();
    if text.chars().count() > 60 {
        let cut: String = text.chars().take(57).collect();
        format!("{cut}...")
    } else {
        text
    }
}

enum Number {
    Value(Value),
    Bool(bool),
}

/// A binary operator other than `and`/`or`. The error is boxed to keep the result small.
#[inline(never)]
fn binary_op(op: BinaryOp, left: &Value, right: &Value) -> Result<Number, Box<Fatal>> {
    let result = match op {
        BinaryOp::Equal | BinaryOp::NotEqual => {
            if matches!(left, Value::Function(_)) || matches!(right, Value::Function(_)) {
                Err(Fatal::type_error("functions cannot be compared"))
            } else if !same_type(left, right) {
                Err(equality_error(op, left, right))
            } else {
                Ok(Number::Bool((left == right) == (op == BinaryOp::Equal)))
            }
        }
        _ => arithmetic(op, left, right),
    };
    result.map_err(Box::new)
}

#[cold]
fn equality_error(op: BinaryOp, left: &Value, right: &Value) -> Fatal {
    Fatal::type_error(format!(
        "`{}` compares values of the same type, found {} and {}",
        op.symbol(),
        left.type_name(),
        right.type_name()
    ))
}

/// Arithmetic and ordering on Int and Float (never mixed).
fn arithmetic(op: BinaryOp, left: &Value, right: &Value) -> Result<Number, Fatal> {
    match (left, right) {
        (Value::Int(a), Value::Int(b)) => int_op(op, a, b),
        (Value::Float(a), Value::Float(b)) => float_op(op, *a, *b),
        (Value::Int(_), Value::Float(_)) | (Value::Float(_), Value::Int(_)) => {
            Err(Fatal::type_error(format!(
                "`{}` cannot mix Int and Float; convert with `int::toFloat` or `float::truncate`",
                op.symbol()
            )))
        }
        _ => {
            let culprit = if matches!(left, Value::Int(_) | Value::Float(_)) {
                right
            } else {
                left
            };
            Err(Fatal::type_error(format!(
                "`{}` needs Int or Float operands, found {}",
                op.symbol(),
                culprit.type_name()
            )))
        }
    }
}

fn int_op(op: BinaryOp, a: &BigInt, b: &BigInt) -> Result<Number, Fatal> {
    let value = |n: BigInt| Ok(Number::Value(Value::int(n)));
    match op {
        BinaryOp::Add => value(a + b),
        BinaryOp::Subtract => value(a - b),
        BinaryOp::Multiply => value(a * b),
        // `BigInt` division truncates toward zero and the remainder takes the sign of the
        // dividend, as SPEC 5.5 requires.
        BinaryOp::Divide if b.is_zero() => Err(Fatal::new("division by zero")),
        BinaryOp::Divide => value(a / b),
        BinaryOp::Remainder if b.is_zero() => Err(Fatal::new("remainder by zero")),
        BinaryOp::Remainder => value(a % b),
        BinaryOp::Less => Ok(Number::Bool(a < b)),
        BinaryOp::LessEqual => Ok(Number::Bool(a <= b)),
        BinaryOp::Greater => Ok(Number::Bool(a > b)),
        BinaryOp::GreaterEqual => Ok(Number::Bool(a >= b)),
        BinaryOp::Equal | BinaryOp::NotEqual => unreachable!("equality is handled before"),
    }
}

fn float_op(op: BinaryOp, a: f64, b: f64) -> Result<Number, Fatal> {
    let value = |x: f64| Value::float(x).map(Number::Value);
    match op {
        BinaryOp::Add => value(a + b),
        BinaryOp::Subtract => value(a - b),
        BinaryOp::Multiply => value(a * b),
        BinaryOp::Divide if b == 0.0 => Err(Fatal::new("division by zero")),
        BinaryOp::Divide => value(a / b),
        BinaryOp::Remainder if b == 0.0 => Err(Fatal::new("remainder by zero")),
        BinaryOp::Remainder => value(a % b),
        BinaryOp::Less => Ok(Number::Bool(a < b)),
        BinaryOp::LessEqual => Ok(Number::Bool(a <= b)),
        BinaryOp::Greater => Ok(Number::Bool(a > b)),
        BinaryOp::GreaterEqual => Ok(Number::Bool(a >= b)),
        BinaryOp::Equal | BinaryOp::NotEqual => unreachable!("equality is handled before"),
    }
}
