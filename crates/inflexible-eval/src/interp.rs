//! The evaluator: a tree-walking interpreter whose call stack lives on the heap (decision 0019).
//!
//! # The machine
//!
//! A call of the program never recurses in Rust. [`Interp::run`] is a loop over a [`Step`]:
//! evaluate an expression, or hand a value to the innermost continuation. What is left to do
//! once a subexpression produces its value (add it to the left operand, evaluate the next
//! argument, return to the caller...) is a [`Kont`] on the continuation stack, `konts`; the
//! values already computed for it wait on the value stack. Leaves (locals, literals, function
//! values, lambdas) and operations on leaves (`n - 1`, `user.name`, `Some(x)`) are evaluated on
//! the spot, without a continuation ([`Interp::quick`]).
//!
//! Inside one function body, evaluating a subexpression may recurse in Rust, as deep as the
//! expressions are nested in the source; a call goes back to the loop with the callee's body. So
//! nested calls cost heap memory, not Rust stack: their number is limited only by
//! [`RunOptions::max_depth`], the same in every host. Past it, the run aborts with
//! "stack overflow".
//!
//! # Frames
//!
//! Local values live in one value stack shared by every call. A call's frame is
//! `stack[base..base + frame_size]`: arguments are evaluated straight onto the top of the stack,
//! so they already sit where the callee's frame starts. Temporaries of the running function
//! (operands, arguments of a call being prepared, `match` subjects) sit above its frame.
//!
//! # Calls and tail calls
//!
//! A call to a function of the program pushes [`Kont::Call`], which remembers the caller's
//! frame, and moves on to the callee's body. When the innermost continuation is already a
//! function boundary, nothing is left to do in the caller once the callee returns: the call is
//! in tail position, so the callee takes over the caller's frame and nothing is pushed. Tail
//! calls (through function values and between different functions too) run in constant memory
//! and do not count towards the depth.
//!
//! # Native callbacks
//!
//! Native functions such as `list::sort` and `list::takeWhile` call back into the program through [`Context::call`],
//! which runs a nested [`Interp::run`] that returns when it reaches its own [`Kont::Exit`]. Each
//! nesting keeps a few Rust frames alive (the native function and the nested loop), so the
//! number of callbacks in progress has its own limit, [`RunOptions::max_callback_depth`], also
//! reported as "stack overflow".
//!
//! The functions of [`Loop`] (`map`, `fold`...) call back too, but past [`NATIVE_LOOP_NESTING`]
//! nested callbacks the machine runs them itself, so recursion through them uses no more Rust
//! stack.
//!
//! # `?`
//!
//! An early return travels up as [`Ctrl::Return`]: the continuations of the current function
//! are dropped up to its boundary, which returns the value (lambdas are functions too).
//!
//! # Stack traces
//!
//! Each function boundary remembers the function that made the call and where (decision 0030).
//! Nothing else is recorded while the program runs: when a fatal error aborts a run,
//! [`Interp::abort`] reads the boundaries it drops into the error's [`Trace`], and a native
//! function that called back adds its own call site as the error passes through it.

use std::collections::HashMap;
use std::rc::Rc;

use inflexible_syntax::Span;
use num_bigint::BigInt;
use num_traits::Zero;

use crate::RunOptions;
use crate::fake::Fakes;
use crate::fatal::{Code, Fatal};
use crate::host::Host;
use crate::ir::{
    self, Binary, BinaryOp, Call, Callee, Expr, FunctionId, Literal, Match, ModuleId, Part,
    Pattern, Program, Rest, TypeModule,
};
use crate::native::{Context, NativeFunction, NativeModule};
use crate::stdlib;
use crate::value::{Closure, Data, Function, Value};

/// Why evaluation stopped before producing a value.
pub(crate) enum Ctrl {
    /// `?` met a failure: the current function returns this value.
    Return(Value),
    Fatal(Box<Fatal>),
}

type R<T> = Result<T, Ctrl>;

/// What the machine does next.
enum Step<'p> {
    /// Evaluate an expression in the current frame.
    Eval(&'p Expr),
    /// Hand a value to the innermost continuation.
    Value(Value),
    /// The run reached its [`Kont::Exit`]: [`Interp::run`] returns the value.
    Done(Value),
}

/// Work left to do once the expression being evaluated produces its value. Values computed
/// earlier for the same expression wait on the value stack. Kept at 24 bytes.
enum Kont<'p> {
    // ----- Function boundaries ---------------------------------------------------------------
    /// A non-tail call in progress: the caller's frame, restored when the callee returns, and
    /// the call's span (for stack traces).
    Call {
        base: u32,
        module: ModuleId,
        code: Code,
        span: Span,
    },
    /// The start of a run (the entry call or a native callback): when the function returns,
    /// [`Interp::run`] returns too.
    Exit {
        base: u32,
        module: ModuleId,
        code: Code,
    },
    /// A constant evaluated for the first time (`expr` is its use, an [`Expr::Constant`]):
    /// the caller's frame, and where to store the value.
    Constant {
        expr: &'p Expr,
        base: u32,
        module: ModuleId,
        code: Code,
    },
    // ----- Expressions -----------------------------------------------------------------------
    /// The line `index` of a block, then the following lines and the result.
    Line {
        block: &'p ir::Block,
        index: u32,
    },
    /// A subject of a `match`; `next` is the index of the following one. The subjects already
    /// evaluated are on the stack.
    Subjects {
        m: &'p Match,
        next: u32,
    },
    /// The function of a call through a value.
    Callee(&'p Call),
    /// The receiver of a method call.
    Receiver(&'p Call),
    /// An argument of a call; `next` is the index of the following one. The callee (when it is
    /// a value) and the arguments already evaluated are on the stack from `at`.
    Args {
        call: &'p Call,
        next: u32,
        at: u32,
    },
    /// An argument of a method call that resolved to a native function. The receiver and the
    /// arguments already evaluated are the top `next` values of the stack.
    NativeArgs {
        call: &'p Call,
        native: &'static NativeFunction,
        next: u32,
    },
    BinaryLeft(&'p Binary),
    /// The left operand is on the stack.
    BinaryRight(&'p Binary),
    AndLeft(&'p Binary),
    AndRight(&'p Binary),
    OrLeft(&'p Binary),
    OrRight(&'p Binary),
    Not(&'p ir::Unary),
    Negate(&'p ir::Unary),
    Try(&'p ir::Unary),
    Field(&'p ir::Field),
    /// A field of a constructor call; the fields already evaluated are on the stack.
    Construct {
        construct: &'p ir::Construct,
        next: u32,
    },
    /// The value being copied by `T(..base, ...)`.
    UpdateBase(&'p ir::Update),
    /// A new field value of `T(..base, ...)`; the base and the values already evaluated are
    /// on the stack.
    Update {
        update: &'p ir::Update,
        next: u32,
    },
    /// The `..rest` of a list literal, evaluated before its items.
    ListRest(&'p ir::List),
    /// An item of a list literal; the rest (if any) and the items already evaluated are on the
    /// stack.
    ListItems {
        list: &'p ir::List,
        next: u32,
    },
    /// An interpolated value; the values already evaluated are on the stack.
    Interpolation {
        interpolation: &'p ir::Interpolation,
        next: u32,
    },
    /// The result of a callback of a list function run by the machine (see [`Loop`]) on the
    /// item `next - 1`; its state is the top four values of the stack.
    Loop {
        call: &'p Call,
        function: Loop,
        next: u32,
    },
    /// The result of the callback of `option::map`, `result::map` or `result::mapError`, to
    /// wrap again.
    Wrap(Loop),
}

/// The standard library functions that call back into the program and that the machine can run
/// itself, as loops of [`Kont::Loop`] (or one [`Kont::Wrap`]), instead of calling their native
/// implementation: then their callbacks are calls like any other, which use no native stack.
/// The machine does so once [`NATIVE_LOOP_NESTING`] native callbacks are in progress, so a
/// recursive function that calls itself through `map` or `fold` is limited by
/// [`RunOptions::max_depth`] only. They behave exactly as their native implementations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Loop {
    Each,
    Map,
    Filter,
    Find,
    Fold,
    MapSome,
    MapOk,
    MapError,
}

impl Loop {
    const ALL: [(&'static NativeModule, &'static str, Loop); 8] = [
        (&stdlib::list::MODULE, "each", Loop::Each),
        (&stdlib::list::MODULE, "map", Loop::Map),
        (&stdlib::list::MODULE, "filter", Loop::Filter),
        (&stdlib::list::MODULE, "find", Loop::Find),
        (&stdlib::list::MODULE, "fold", Loop::Fold),
        (&stdlib::option::MODULE, "map", Loop::MapSome),
        (&stdlib::result::MODULE, "map", Loop::MapOk),
        (&stdlib::result::MODULE, "mapError", Loop::MapError),
    ];
}

/// How a callback of a standard library function run by the machine went.
enum Callback<'p> {
    /// It ran on the spot.
    Done(Value),
    /// It is a call of the program, left to the machine: the next step.
    Called(Step<'p>),
}

/// The module whose functions are the methods of a receiver.
enum Methods {
    Native(&'static NativeModule),
    Project(ModuleId),
}

/// What a function value calls.
enum Target {
    Function(FunctionId, Option<Rc<[Value]>>),
    Native(&'static NativeFunction),
}

/// What `receiver.name(...)` calls.
enum Method {
    /// A function stored in the receiver's field `name`, called without the receiver.
    Field(Value),
    /// A method of a project module, called with the receiver first.
    Function(FunctionId, Value),
    /// A method of a stdlib module, called with the receiver first.
    Native(&'static NativeFunction, Value),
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
    /// The fake capabilities that the running test built (decision 0032); dropped with the
    /// interpreter, so each test starts with none.
    fakes: Fakes,
    max_depth: usize,
    max_callback_depth: usize,
    /// Machine steps left before the run aborts; `u64::MAX` when there is no limit.
    steps_left: u64,
    /// The limit of [`RunOptions::max_steps`], for the error message.
    max_steps: Option<u64>,
    /// Function boundaries on `konts`: non-tail calls, constants and runs in progress.
    depth: usize,
    /// Native callbacks in progress (nested runs).
    callbacks: usize,
    stack: Vec<Value>,
    konts: Vec<Kont<'p>>,
    /// Start of the current frame.
    base: usize,
    /// Module of the running function, for error locations.
    module: ModuleId,
    /// The running function (or constant), for stack traces.
    code: Code,
    literals: Vec<Value>,
    handles: Vec<Rc<ir::Function>>,
    function_values: Vec<Option<Value>>,
    ctors: Vec<RuntimeCtor>,
    constants: Vec<ConstState>,
    no_captures: Rc<[Value]>,
    truth: [Value; 2],
    /// The native functions run as [`Loop`]s.
    loops: Vec<(&'static NativeFunction, Loop)>,
    /// How many constructors each project type has (`json::serialize` writes records and sum
    /// types differently).
    cases: HashMap<&'p str, usize>,
}

/// Up to this many native callbacks in progress, the functions of [`Loop`] run natively, which
/// iterates over lists faster; deeper, the machine runs them, so that recursion through them
/// stops using native stack.
const NATIVE_LOOP_NESTING: usize = 8;

/// Placeholder for frame slots not written yet (cheap: no allocation).
const EMPTY: Value = Value::Float(0.0);

impl<'p, 'h> Interp<'p, 'h> {
    pub(crate) fn new(program: &'p Program, host: &'h mut dyn Host, options: &RunOptions) -> Self {
        let literals = program
            .literals
            .iter()
            .map(|literal| match literal {
                Literal::Int(n) => Value::int(n.clone()),
                Literal::Float(x) => Value::finite(*x),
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
                        path: None,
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
            fakes: Fakes::default(),
            max_depth: options.max_depth,
            max_callback_depth: options.max_callback_depth,
            steps_left: options.max_steps.unwrap_or(u64::MAX),
            max_steps: options.max_steps,
            depth: 0,
            callbacks: 0,
            stack: Vec::with_capacity(256),
            konts: Vec::with_capacity(256),
            base: 0,
            module: program.entry,
            code: Code::HOST,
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
            loops: Loop::ALL
                .iter()
                .filter_map(|&(module, name, function)| {
                    module.function(name).map(|native| (native, function))
                })
                .collect(),
            cases: {
                let mut cases = HashMap::new();
                for ctor in &program.constructors {
                    *cases.entry(ctor.type_name.as_str()).or_insert(0) += 1;
                }
                cases
            },
        }
    }

    /// Calls a top-level function with `args` (the entry point of a run).
    pub(crate) fn call_top_level(
        &mut self,
        function: FunctionId,
        args: Vec<Value>,
    ) -> Result<Value, Fatal> {
        let program = self.program;
        let def = &program.functions[function as usize];
        if args.len() != def.arity as usize {
            return Err(arity_error(&def.name, def.arity as usize, args.len())
                .at(program.module_path(def.module), def.span));
        }
        self.module = def.module;
        if self.depth >= self.max_depth {
            return Err(Fatal::new("stack overflow").at(self.module_path(), def.span));
        }
        let base = self.stack.len();
        self.stack.extend(args);
        self.start(base, function, None).map_err(|fatal| *fatal)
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

    // ----- The machine ----------------------------------------------------------------------

    /// Runs the function `id`, whose arguments are at `stack[base..]`, in a nested run of the
    /// machine: the entry call and native callbacks. The caller has checked the depth.
    fn start(
        &mut self,
        base: usize,
        id: FunctionId,
        captured: Option<Rc<[Value]>>,
    ) -> Result<Value, Box<Fatal>> {
        let program = self.program;
        let def = &program.functions[id as usize];
        // A body such as `x * 2` needs no machine.
        if is_quick_body(&def.body) {
            return self
                .quick_call(id, captured, base, None)
                .map_err(|ctrl| match ctrl {
                    Ctrl::Fatal(fatal) => fatal,
                    Ctrl::Return(_) => unreachable!("quick_call returns early returns"),
                });
        }
        let (caller_base, caller_module, caller_code) = (self.base as u32, self.module, self.code);
        self.enter(id, captured, base);
        self.konts.push(Kont::Exit {
            base: caller_base,
            module: caller_module,
            code: caller_code,
        });
        self.depth += 1;
        self.run(Step::Eval(&def.body))
    }

    /// Runs the machine until it reaches the [`Kont::Exit`] on top of `konts` when it started.
    /// On a fatal error, the continuations up to that exit are dropped and the caller's frame
    /// is restored.
    fn run(&mut self, mut step: Step<'p>) -> Result<Value, Box<Fatal>> {
        loop {
            if self.steps_left == 0 {
                let fatal = self.step_limit();
                return Err(self.abort(fatal));
            }
            self.steps_left -= 1;
            let next = match step {
                Step::Eval(expr) => self.eval(expr),
                Step::Value(value) => self.resume(value),
                Step::Done(value) => return Ok(value),
            };
            step = match next {
                Ok(step) => step,
                Err(Ctrl::Return(value)) => match self.early_return(value) {
                    Ok(step) => step,
                    Err(fatal) => return Err(self.abort(fatal)),
                },
                Err(Ctrl::Fatal(fatal)) => return Err(self.abort(fatal)),
            };
        }
    }

    /// The fatal error for a run that used all of its [`RunOptions::max_steps`].
    #[cold]
    fn step_limit(&self) -> Box<Fatal> {
        let limit = self.max_steps.unwrap_or(u64::MAX);
        Box::new(Fatal::new(format!(
            "the program ran too long (more than {limit} steps); it may never end"
        )))
    }

    /// Leaves the current frame for the caller's: `base`, `module` and `code` come from the
    /// boundary just popped.
    fn leave(&mut self, base: u32, module: ModuleId, code: Code) {
        self.stack.truncate(self.base);
        self.base = base as usize;
        self.module = module;
        self.code = code;
        self.depth -= 1;
    }

    /// `?` returns `value` from the current function: its pending work is dropped, and the
    /// value goes to its boundary.
    #[cold]
    #[inline(never)]
    fn early_return(&mut self, value: Value) -> Result<Step<'p>, Box<Fatal>> {
        loop {
            match self.konts.last() {
                Some(Kont::Call { .. } | Kont::Exit { .. }) => return Ok(Step::Value(value)),
                Some(&Kont::Constant {
                    expr,
                    base,
                    module,
                    code,
                }) => {
                    self.konts.pop();
                    self.leave(base, module, code);
                    let span = match expr {
                        Expr::Constant(_, span) => *span,
                        _ => Span::empty(0),
                    };
                    let fatal = Fatal::type_error("`?` used in a constant");
                    return Err(Box::new(fatal.at(self.module_path(), span)));
                }
                Some(_) => {
                    self.konts.pop();
                }
                None => unreachable!("every run starts with an exit"),
            }
        }
    }

    /// Drops the continuations of the current run after a fatal error, up to its exit. The
    /// function boundaries dropped are the calls that led to the error: they go into its stack
    /// trace, which costs nothing until an error happens (decision 0030).
    #[cold]
    #[inline(never)]
    fn abort(&mut self, mut fatal: Box<Fatal>) -> Box<Fatal> {
        fatal.trace.start(self.code);
        while let Some(kont) = self.konts.pop() {
            match kont {
                Kont::Call {
                    base,
                    module,
                    code,
                    span,
                } => {
                    fatal.trace.push(code, module, span);
                    self.leave(base, module, code);
                }
                Kont::Constant {
                    expr,
                    base,
                    module,
                    code,
                } => {
                    if let Expr::Constant(_, span) = expr {
                        fatal.trace.push(code, module, *span);
                    }
                    self.leave(base, module, code);
                }
                Kont::Exit { base, module, code } => {
                    self.leave(base, module, code);
                    break;
                }
                _ => {}
            }
        }
        fatal
    }

    /// Hands `value` to the innermost continuation.
    fn resume(&mut self, value: Value) -> R<Step<'p>> {
        let mut kont = self.konts.pop();
        while let Some(Kont::Call {
            base, module, code, ..
        }) = kont
        {
            self.leave(base, module, code);
            kont = self.konts.pop();
        }
        let Some(kont) = kont else {
            unreachable!("every run ends at its exit");
        };
        match kont {
            Kont::Call { .. } => unreachable!("calls were left above"),
            Kont::Exit { base, module, code } => {
                self.leave(base, module, code);
                Ok(Step::Done(value))
            }
            Kont::Constant {
                expr,
                base,
                module,
                code,
            } => {
                self.leave(base, module, code);
                if let Expr::Constant(id, _) = expr {
                    self.constants[*id as usize] = ConstState::Done(value.clone());
                }
                Ok(Step::Value(value))
            }
            Kont::Line { block, index } => {
                let index = index as usize;
                if let ir::Line::Let(slot, _) = &block.lines[index] {
                    self.stack[self.base + *slot as usize] = value;
                }
                self.lines(block, index + 1)
            }
            Kont::Subjects { m, next } => self.subject(m, next as usize, value),
            Kont::Callee(call) => self.callee(call, value),
            Kont::Receiver(call) => self.receiver(call, value),
            Kont::Args { call, next, at } => {
                self.stack.push(value);
                self.args(call, next as usize, at as usize)
            }
            Kont::NativeArgs { call, native, next } => {
                self.stack.push(value);
                self.native_args(call, native, next as usize)
            }
            Kont::BinaryLeft(binary) => self.binary_right(binary, value),
            Kont::BinaryRight(binary) => {
                let left = self.pop();
                self.binary_value(binary, &left, &value).map(Step::Value)
            }
            Kont::AndLeft(binary) => self.logic_left(binary, false, value),
            Kont::AndRight(binary) => self.logic_right(binary, false, value),
            Kont::OrLeft(binary) => self.logic_left(binary, true, value),
            Kont::OrRight(binary) => self.logic_right(binary, true, value),
            Kont::Not(unary) => self.not(unary, value).map(Step::Value),
            Kont::Negate(unary) => self.negate(unary, value).map(Step::Value),
            Kont::Try(unary) => self.try_(unary, value).map(Step::Value),
            Kont::Field(field) => self.field(field, value).map(Step::Value),
            Kont::Construct { construct, next } => {
                self.stack.push(value);
                self.construct(construct, next as usize)
            }
            Kont::UpdateBase(update) => self.update_base(update, value),
            Kont::Update { update, next } => {
                self.stack.push(value);
                self.update(update, next as usize)
            }
            Kont::ListRest(list) => self.list_rest(list, value),
            Kont::ListItems { list, next } => {
                self.stack.push(value);
                self.list_items(list, next as usize)
            }
            Kont::Interpolation {
                interpolation,
                next,
            } => self.interpolated(interpolation, next as usize, value),
            Kont::Loop {
                call,
                function,
                next,
            } => self.loop_result(call, function, next as usize, value),
            Kont::Wrap(function) => Ok(Step::Value(match function {
                Loop::MapSome => Value::some(value),
                Loop::MapOk => Value::ok(value),
                _ => Value::err(value),
            })),
        }
    }

    /// Evaluates `expr` later: `kont` receives its value.
    fn descend(&mut self, kont: Kont<'p>, expr: &'p Expr) -> R<Step<'p>> {
        self.konts.push(kont);
        self.eval(expr)
    }

    fn pop(&mut self) -> Value {
        self.stack.pop().unwrap_or(EMPTY)
    }

    // ----- Expressions ----------------------------------------------------------------------

    /// The value of `expr` computed on the spot, when it is a leaf or an operation on leaves
    /// (`n - 1`, `user.name`, `Some(x)`); `None` for every other expression, which goes
    /// through the machine.
    #[inline(always)]
    fn quick(&mut self, expr: &'p Expr) -> R<Option<Value>> {
        match expr {
            Expr::Local(slot) => Ok(Some(self.stack[self.base + *slot as usize].clone())),
            Expr::Literal(id) => Ok(Some(self.literals[*id as usize].clone())),
            _ => self.quick_other(expr),
        }
    }

    fn quick_other(&mut self, expr: &'p Expr) -> R<Option<Value>> {
        Ok(Some(match expr {
            Expr::Binary(binary) if is_leaf(&binary.left) && is_leaf(&binary.right) => {
                let left = self.leaf(&binary.left);
                let right = self.leaf(&binary.right);
                self.binary_value(binary, &left, &right)?
            }
            Expr::Field(field) if is_leaf(&field.target) => {
                let target = self.leaf(&field.target);
                self.field(field, target)?
            }
            Expr::Construct(construct) if construct.fields.iter().all(is_leaf) => {
                self.construct_leaves(construct)
            }
            Expr::Not(unary) if is_leaf(&unary.operand) => {
                let value = self.leaf(&unary.operand);
                self.not(unary, value)?
            }
            Expr::Function(_) | Expr::Native(_) | Expr::NativeConstant(_) | Expr::Lambda(_) => {
                self.leaf(expr)
            }
            Expr::Constant(id, _) => match &self.constants[*id as usize] {
                ConstState::Done(value) => value.clone(),
                _ => return Ok(None),
            },
            _ => return Ok(None),
        }))
    }

    /// The value of a leaf (see [`is_leaf`]).
    #[inline]
    fn leaf(&mut self, expr: &'p Expr) -> Value {
        match expr {
            Expr::Local(slot) => self.stack[self.base + *slot as usize].clone(),
            Expr::Literal(id) => self.literals[*id as usize].clone(),
            _ => self.other_leaf(expr),
        }
    }

    #[inline(never)]
    fn other_leaf(&mut self, expr: &'p Expr) -> Value {
        match expr {
            Expr::Function(id) => self.function_value(*id),
            Expr::Native(id) => native_value(stdlib::function(*id)),
            Expr::NativeConstant(id) => (stdlib::constant(*id).value)(),
            Expr::Lambda(lambda) => self.lambda(lambda),
            Expr::Local(slot) => self.stack[self.base + *slot as usize].clone(),
            Expr::Literal(id) => self.literals[*id as usize].clone(),
            _ => unreachable!("not a leaf"),
        }
    }

    fn eval(&mut self, expr: &'p Expr) -> R<Step<'p>> {
        match expr {
            Expr::Call(call) => self.call(call),
            Expr::Match(m) => self.subjects(m, 0),
            Expr::Block(block) => self.lines(block, 0),
            _ => match self.quick(expr)? {
                Some(value) => Ok(Step::Value(value)),
                None => self.eval_other(expr),
            },
        }
    }

    /// An expression that is neither a call, a `match`, a block nor [quick](Self::quick).
    fn eval_other(&mut self, expr: &'p Expr) -> R<Step<'p>> {
        match expr {
            Expr::Binary(binary) => match self.quick(&binary.left)? {
                Some(left) => self.binary_right(binary, left),
                None => self.descend(Kont::BinaryLeft(binary), &binary.left),
            },
            Expr::And(binary) => match self.quick(&binary.left)? {
                Some(left) => self.logic_left(binary, false, left),
                None => self.descend(Kont::AndLeft(binary), &binary.left),
            },
            Expr::Or(binary) => match self.quick(&binary.left)? {
                Some(left) => self.logic_left(binary, true, left),
                None => self.descend(Kont::OrLeft(binary), &binary.left),
            },
            Expr::Not(unary) => match self.quick(&unary.operand)? {
                Some(value) => self.not(unary, value).map(Step::Value),
                None => self.descend(Kont::Not(unary), &unary.operand),
            },
            Expr::Negate(unary) => match self.quick(&unary.operand)? {
                Some(value) => self.negate(unary, value).map(Step::Value),
                None => self.descend(Kont::Negate(unary), &unary.operand),
            },
            Expr::Try(unary) => match self.quick(&unary.operand)? {
                Some(value) => self.try_(unary, value).map(Step::Value),
                None => self.descend(Kont::Try(unary), &unary.operand),
            },
            Expr::Field(field) => match self.quick(&field.target)? {
                Some(value) => self.field(field, value).map(Step::Value),
                None => self.descend(Kont::Field(field), &field.target),
            },
            Expr::Construct(construct) => self.construct(construct, 0),
            Expr::Update(update) => match self.quick(&update.base)? {
                Some(value) => self.update_base(update, value),
                None => self.descend(Kont::UpdateBase(update), &update.base),
            },
            Expr::List(list) => match &list.rest {
                Some(rest) => match self.quick(rest)? {
                    Some(value) => self.list_rest(list, value),
                    None => self.descend(Kont::ListRest(list), rest),
                },
                None => self.list_items(list, 0),
            },
            Expr::Interpolation(interpolation) => self.interpolation(interpolation, 0),
            Expr::Constant(id, span) => self.constant(expr, *id, *span),
            Expr::Call(call) => self.call(call),
            Expr::Match(m) => self.subjects(m, 0),
            Expr::Block(block) => self.lines(block, 0),
            Expr::Literal(_)
            | Expr::Local(_)
            | Expr::Function(_)
            | Expr::Native(_)
            | Expr::NativeConstant(_)
            | Expr::Lambda(_) => Ok(Step::Value(self.leaf(expr))),
        }
    }

    /// The lines of `block` from `index` on, then its result (in tail position: no
    /// continuation is pushed for it).
    fn lines(&mut self, block: &'p ir::Block, mut index: usize) -> R<Step<'p>> {
        while let Some(line) = block.lines.get(index) {
            let (slot, expr) = match line {
                ir::Line::Let(slot, expr) => (Some(*slot), expr),
                ir::Line::Expr(expr) => (None, expr),
            };
            match self.quick(expr)? {
                Some(value) => {
                    if let Some(slot) = slot {
                        self.stack[self.base + slot as usize] = value;
                    }
                    index += 1;
                }
                None => {
                    let index = index as u32;
                    return self.descend(Kont::Line { block, index }, expr);
                }
            }
        }
        self.eval(&block.result)
    }

    #[inline(never)]
    fn constant(&mut self, expr: &'p Expr, id: ir::ConstId, span: Span) -> R<Step<'p>> {
        let program = self.program;
        let def = &program.constants[id as usize];
        if let ConstState::InProgress = self.constants[id as usize] {
            let message = format!("constant `{}` depends on itself", def.name);
            return self.fail(Fatal::type_error(message), span);
        }
        if self.depth >= self.max_depth {
            return self.fail(Fatal::new("stack overflow"), span);
        }
        self.constants[id as usize] = ConstState::InProgress;
        self.konts.push(Kont::Constant {
            expr,
            base: self.base as u32,
            module: self.module,
            code: self.code,
        });
        self.depth += 1;
        let base = self.stack.len();
        self.stack.resize(base + def.frame_size as usize, EMPTY);
        self.base = base;
        self.module = def.module;
        self.code = Code::constant(id);
        Ok(Step::Eval(&def.body))
    }

    #[inline(never)]
    fn not(&mut self, unary: &'p ir::Unary, value: Value) -> R<Value> {
        match value.as_bool() {
            Ok(b) => Ok(self.truth[usize::from(!b)].clone()),
            Err(fatal) => self.fail(operand_error("not", fatal), unary.span),
        }
    }

    #[inline(never)]
    fn negate(&mut self, unary: &'p ir::Unary, value: Value) -> R<Value> {
        match value {
            Value::Int(n) => Ok(Value::int(-&*n)),
            Value::Float(x) => Ok(Value::finite(-x)),
            other => {
                let message = format!("`-` needs an Int or a Float, found {}", other.type_name());
                self.fail(Fatal::type_error(message), unary.span)
            }
        }
    }

    #[inline(never)]
    fn try_(&mut self, unary: &'p ir::Unary, value: Value) -> R<Value> {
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
    fn field(&mut self, field: &'p ir::Field, target: Value) -> R<Value> {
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

    /// The fields of `construct` from `next` on, then the value.
    fn construct(&mut self, construct: &'p ir::Construct, mut next: usize) -> R<Step<'p>> {
        if construct.fields.is_empty()
            && let Some(value) = &self.ctors[construct.ctor as usize].nullary
        {
            return Ok(Step::Value(value.clone()));
        }
        while let Some(field) = construct.fields.get(next) {
            next += 1;
            match self.quick(field)? {
                Some(value) => self.stack.push(value),
                None => {
                    let next = next as u32;
                    return self.descend(Kont::Construct { construct, next }, field);
                }
            }
        }
        let fields = self
            .stack
            .split_off(self.stack.len() - construct.fields.len());
        let ctor = &self.ctors[construct.ctor as usize];
        Ok(Step::Value(Value::Data(Rc::new(Data {
            type_name: ctor.type_name.clone(),
            constructor: ctor.name.clone(),
            fields,
            field_names: ctor.field_names.clone(),
            path: None,
        }))))
    }

    /// A constructor call whose fields are all leaves.
    fn construct_leaves(&mut self, construct: &'p ir::Construct) -> Value {
        let ctor = construct.ctor as usize;
        if construct.fields.is_empty()
            && let Some(value) = &self.ctors[ctor].nullary
        {
            return value.clone();
        }
        let fields = construct
            .fields
            .iter()
            .map(|field| self.leaf(field))
            .collect();
        let ctor = &self.ctors[ctor];
        Value::Data(Rc::new(Data {
            type_name: ctor.type_name.clone(),
            constructor: ctor.name.clone(),
            fields,
            field_names: ctor.field_names.clone(),
            path: None,
        }))
    }

    #[inline(never)]
    fn update_base(&mut self, update: &'p ir::Update, base: Value) -> R<Step<'p>> {
        let ctor = &self.ctors[update.ctor as usize];
        match &base {
            Value::Data(data)
                if data.type_name == ctor.type_name && data.constructor == ctor.name => {}
            other => {
                let found = match other {
                    Value::Data(data) => format!("`{}`", data.constructor),
                    other => other.type_name(),
                };
                let message = format!("cannot copy {found} as `{}`", ctor.name);
                return self.fail(Fatal::type_error(message), update.span);
            }
        }
        self.stack.push(base);
        self.update(update, 0)
    }

    /// The new field values of `update` from `next` on, then the copy.
    fn update(&mut self, update: &'p ir::Update, mut next: usize) -> R<Step<'p>> {
        while let Some((_, expr)) = update.updates.get(next) {
            next += 1;
            match self.quick(expr)? {
                Some(value) => self.stack.push(value),
                None => {
                    let next = next as u32;
                    return self.descend(Kont::Update { update, next }, expr);
                }
            }
        }
        let start = self.stack.len() - update.updates.len();
        let values = self.stack.split_off(start);
        let Value::Data(mut data) = self.pop() else {
            unreachable!("the base was checked");
        };
        let fields = &mut Rc::make_mut(&mut data).fields;
        for ((index, _), value) in update.updates.iter().zip(values) {
            fields[*index as usize] = value;
        }
        Ok(Step::Value(Value::Data(data)))
    }

    #[inline(never)]
    fn list_rest(&mut self, list: &'p ir::List, rest: Value) -> R<Step<'p>> {
        if !matches!(rest, Value::List(_)) {
            let message = format!("`..` needs a List, found {}", rest.type_name());
            return self.fail(Fatal::type_error(message), list.rest_span);
        }
        self.stack.push(rest);
        self.list_items(list, 0)
    }

    /// The items of `list` from `next` on, then the list.
    fn list_items(&mut self, list: &'p ir::List, mut next: usize) -> R<Step<'p>> {
        while let Some(item) = list.items.get(next) {
            next += 1;
            match self.quick(item)? {
                Some(value) => self.stack.push(value),
                None => {
                    let next = next as u32;
                    return self.descend(Kont::ListItems { list, next }, item);
                }
            }
        }
        let start = self.stack.len() - list.items.len();
        if list.rest.is_none() {
            let items: imbl::Vector<Value> = self.stack.drain(start..).collect();
            return Ok(Step::Value(Value::List(items)));
        }
        let front = self.stack.split_off(start);
        let Value::List(mut items) = self.pop() else {
            unreachable!("the rest was checked");
        };
        for value in front.into_iter().rev() {
            items.push_front(value);
        }
        Ok(Step::Value(Value::List(items)))
    }

    fn lambda(&mut self, lambda: &'p ir::Lambda) -> Value {
        let captured: Rc<[Value]> = lambda
            .captures
            .iter()
            .map(|slot| self.stack[self.base + *slot as usize].clone())
            .collect();
        Value::Function(Rc::new(Function::Closure(Closure {
            code: self.handles[lambda.function as usize].clone(),
            captured,
        })))
    }

    /// The interpolated values of `interpolation` from part `next` on, then the string.
    fn interpolation(
        &mut self,
        interpolation: &'p ir::Interpolation,
        mut next: usize,
    ) -> R<Step<'p>> {
        while let Some(part) = interpolation.parts.get(next) {
            next += 1;
            if let Part::Expr(expr, span) = part {
                match self.quick(expr)? {
                    Some(value) => self.push_interpolated(value, *span)?,
                    None => {
                        let next = next as u32;
                        let kont = Kont::Interpolation {
                            interpolation,
                            next,
                        };
                        return self.descend(kont, expr);
                    }
                }
            }
        }
        let count = interpolation
            .parts
            .iter()
            .filter(|part| matches!(part, Part::Expr(..)))
            .count();
        let start = self.stack.len() - count;
        let mut text = String::new();
        let mut values = self.stack.drain(start..);
        for part in &interpolation.parts {
            match part {
                Part::Text(literal) => text.push_str(literal),
                Part::Expr(..) => {
                    if let Some(Value::String(s)) = values.next() {
                        text.push_str(&s);
                    }
                }
            }
        }
        drop(values);
        Ok(Step::Value(Value::string(text)))
    }

    /// The value of the part `next - 1` of `interpolation`, then the following parts.
    fn interpolated(
        &mut self,
        interpolation: &'p ir::Interpolation,
        next: usize,
        value: Value,
    ) -> R<Step<'p>> {
        if let Part::Expr(_, span) = &interpolation.parts[next - 1] {
            self.push_interpolated(value, *span)?;
        }
        self.interpolation(interpolation, next)
    }

    fn push_interpolated(&mut self, value: Value, span: Span) -> R<()> {
        if let Value::String(_) = value {
            self.stack.push(value);
            return Ok(());
        }
        let message = format!(
            "interpolated values must be Strings, found {}",
            value.type_name()
        );
        self.fail(Fatal::type_error(message), span)
    }

    // ----- Operators ------------------------------------------------------------------------

    /// The left operand of `binary` is known: evaluates the right one.
    fn binary_right(&mut self, binary: &'p Binary, left: Value) -> R<Step<'p>> {
        match self.quick(&binary.right)? {
            Some(right) => self.binary_value(binary, &left, &right).map(Step::Value),
            None => {
                self.stack.push(left);
                self.descend(Kont::BinaryRight(binary), &binary.right)
            }
        }
    }

    fn binary_value(&self, binary: &'p Binary, left: &Value, right: &Value) -> R<Value> {
        match binary_op(binary.op, left, right) {
            Ok(Number::Value(value)) => Ok(value),
            Ok(Number::Bool(b)) => Ok(self.truth[usize::from(b)].clone()),
            Err(fatal) => Err(self.located(*fatal, binary.span)),
        }
    }

    /// `and`/`or` once the left operand is known: the right one is evaluated only if needed.
    #[inline(never)]
    fn logic_left(&mut self, binary: &'p Binary, is_or: bool, left: Value) -> R<Step<'p>> {
        let left = match left.as_bool() {
            Ok(b) => b,
            Err(fatal) => {
                let word = if is_or { "or" } else { "and" };
                return self.fail(operand_error(word, fatal), binary.left_span);
            }
        };
        if left == is_or {
            return Ok(Step::Value(self.truth[usize::from(left)].clone()));
        }
        match self.quick(&binary.right)? {
            Some(right) => self.logic_right(binary, is_or, right),
            None if is_or => self.descend(Kont::OrRight(binary), &binary.right),
            None => self.descend(Kont::AndRight(binary), &binary.right),
        }
    }

    #[inline(never)]
    fn logic_right(&mut self, binary: &'p Binary, is_or: bool, right: Value) -> R<Step<'p>> {
        match right.as_bool() {
            Ok(b) => Ok(Step::Value(self.truth[usize::from(b)].clone())),
            Err(fatal) => {
                let word = if is_or { "or" } else { "and" };
                self.fail(operand_error(word, fatal), binary.right_span)
            }
        }
    }

    // ----- Calls ----------------------------------------------------------------------------

    fn call(&mut self, call: &'p Call) -> R<Step<'p>> {
        match &call.callee {
            Callee::Function(_) | Callee::Native(_) => {
                let at = self.stack.len();
                self.args(call, 0, at)
            }
            Callee::Value(expr) => match self.quick(expr)? {
                Some(value) => self.callee(call, value),
                None => self.descend(Kont::Callee(call), expr),
            },
            Callee::Method(_) => match self.quick(&call.args[0])? {
                Some(value) => self.receiver(call, value),
                None => self.descend(Kont::Receiver(call), &call.args[0]),
            },
        }
    }

    /// The function of a call through a value is known: it waits on the stack, below the
    /// arguments.
    fn callee(&mut self, call: &'p Call, function: Value) -> R<Step<'p>> {
        if function_target(&function).is_none() {
            return self.fail(not_callable(&function), call.span);
        }
        let at = self.stack.len();
        self.stack.push(function);
        self.args(call, 0, at)
    }

    /// The receiver of a method call is known: resolves the method before evaluating the
    /// arguments.
    #[inline(never)]
    fn receiver(&mut self, call: &'p Call, receiver: Value) -> R<Step<'p>> {
        let Callee::Method(name) = &call.callee else {
            unreachable!("only method calls have a receiver");
        };
        let at = self.stack.len();
        match self.method_target(receiver, name) {
            Ok(Method::Native(native, receiver)) => {
                self.stack.push(receiver);
                self.native_args(call, native, 1)
            }
            Ok(Method::Function(id, receiver)) => {
                let function = self.function_value(id);
                self.stack.push(function);
                self.stack.push(receiver);
                self.args(call, 1, at)
            }
            Ok(Method::Field(function)) => {
                self.stack.push(function);
                self.args(call, 1, at)
            }
            Err(fatal) => self.fail(fatal, call.span),
        }
    }

    /// The arguments of `call` from `next` on, then the call. What was pushed for the call
    /// starts at `at`.
    fn args(&mut self, call: &'p Call, mut next: usize, at: usize) -> R<Step<'p>> {
        while let Some(arg) = call.args.get(next) {
            next += 1;
            match self.quick(arg)? {
                Some(value) => self.stack.push(value),
                None => {
                    let (next, at) = (next as u32, at as u32);
                    return self.descend(Kont::Args { call, next, at }, arg);
                }
            }
        }
        self.perform(call, at)
    }

    /// The arguments of a method call that resolved to `native`, from `next` on, then the
    /// call. The receiver and the arguments already evaluated are the top `next` values.
    fn native_args(
        &mut self,
        call: &'p Call,
        native: &'static NativeFunction,
        mut next: usize,
    ) -> R<Step<'p>> {
        while let Some(arg) = call.args.get(next) {
            next += 1;
            match self.quick(arg)? {
                Some(value) => self.stack.push(value),
                None => {
                    let next = next as u32;
                    return self.descend(Kont::NativeArgs { call, native, next }, arg);
                }
            }
        }
        let at = self.stack.len() - call.args.len();
        self.call_native(call, native, at, Some(method_name(call)))
    }

    /// Performs `call`, whose callee (when it is a value) and arguments are at `stack[at..]`.
    fn perform(&mut self, call: &'p Call, at: usize) -> R<Step<'p>> {
        let (target, method) = match &call.callee {
            Callee::Function(id) => (Target::Function(*id, None), None),
            Callee::Native(id) => return self.call_native(call, stdlib::function(*id), at, None),
            Callee::Value(_) | Callee::Method(_) => {
                let function = self.stack.remove(at);
                let Some(target) = function_target(&function) else {
                    return self.fail(not_callable(&function), call.span);
                };
                // A method of a module gets the receiver too; a function in a field does not.
                let with_receiver = matches!(call.callee, Callee::Method(_))
                    && self.stack.len() - at == call.args.len();
                (target, with_receiver.then(|| method_name(call)))
            }
        };
        match target {
            Target::Native(native) => self.call_native(call, native, at, method),
            Target::Function(function, captured) => {
                let def = &self.program.functions[function as usize];
                let count = self.stack.len() - at;
                if count != def.arity as usize {
                    let fatal = match method {
                        Some(name) => method_arity_error(name, def.arity as usize, count),
                        None => arity_error(&def.name, def.arity as usize, count),
                    };
                    return self.fail(fatal, call.span);
                }
                self.call_function(function, captured, at, call.span)
            }
        }
    }

    fn call_native(
        &mut self,
        call: &'p Call,
        native: &'static NativeFunction,
        at: usize,
        method: Option<&str>,
    ) -> R<Step<'p>> {
        let count = self.stack.len() - at;
        if count != native.arity {
            let fatal = match method {
                Some(name) => method_arity_error(name, native.arity, count),
                None => native_arity_error(native, count),
            };
            return self.fail(fatal, call.span);
        }
        if self.callbacks >= NATIVE_LOOP_NESTING.min(self.max_callback_depth)
            && let Some(&(_, function)) = self.loops.iter().find(|(f, _)| std::ptr::eq(*f, native))
        {
            return self.start_loop(call, function, at);
        }
        let args = self.stack.split_off(at);
        if native.name == "decode" && matches!(native.module, "json" | "resource") {
            return self.call_decode(call, args);
        }
        match (native.function)(self, args) {
            Ok(value) => Ok(Step::Value(value)),
            Err(fatal) => Err(self.native_failed(fatal, call.span)),
        }
    }

    /// A native function called at `span` failed. When the error comes from a function of the
    /// program it called back, the interpreter has started its trace, and this call is the
    /// next caller outwards; otherwise the native function itself failed here.
    #[cold]
    #[inline(never)]
    fn native_failed(&self, mut fatal: Fatal, span: Span) -> Ctrl {
        if fatal.trace.started() {
            fatal.trace.push(self.code, self.module, span);
        }
        self.located(fatal, span)
    }

    /// `j.decode()` and `r.decode()`: reads the document as the type the checker
    /// recorded for this call (decision 0024).
    fn call_decode(&mut self, call: &'p Call, args: Vec<Value>) -> R<Step<'p>> {
        let program = self.program;
        let Some(decoder) = program.decodes.get(&(self.module, call.span)) else {
            return self.fail(
                Fatal::type_error("a `decode` call without the type it reads"),
                call.span,
            );
        };
        let [doc] = <[Value; 1]>::try_from(args).unwrap_or_else(|_| [Value::unit()]);
        match stdlib::decode::decode(self, decoder, &doc) {
            Ok(value) => Ok(Step::Value(value)),
            Err(fatal) => Err(self.native_failed(fatal, call.span)),
        }
    }

    /// Calls the function `id`, whose arguments are at `stack[at..]`. In tail position the
    /// callee takes over the current frame; otherwise the caller's frame is pushed as a
    /// [`Kont::Call`].
    fn call_function(
        &mut self,
        id: FunctionId,
        captured: Option<Rc<[Value]>>,
        at: usize,
        span: Span,
    ) -> R<Step<'p>> {
        let base = match self.konts.last() {
            Some(Kont::Call { .. } | Kont::Exit { .. } | Kont::Constant { .. }) => {
                self.stack.drain(self.base..at);
                self.base
            }
            _ => {
                if self.depth >= self.max_depth {
                    return self.fail(Fatal::new("stack overflow"), span);
                }
                self.konts.push(Kont::Call {
                    base: self.base as u32,
                    module: self.module,
                    code: self.code,
                    span,
                });
                self.depth += 1;
                at
            }
        };
        let body = self.enter(id, captured, base);
        Ok(Step::Eval(body))
    }

    /// Sets up the frame of the function `id` at `base`, where its arguments already are, and
    /// returns its body.
    fn enter(&mut self, id: FunctionId, captured: Option<Rc<[Value]>>, base: usize) -> &'p Expr {
        let program = self.program;
        let def = &program.functions[id as usize];
        self.stack.resize(base + def.frame_size as usize, EMPTY);
        if let Some(values) = captured {
            for (slot, value) in def.capture_slots.iter().zip(values.iter()) {
                self.stack[base + *slot as usize] = value.clone();
            }
        }
        self.base = base;
        self.module = def.module;
        self.code = Code::function(id);
        &def.body
    }

    /// What `receiver.name(...)` calls (decision 0015): a function stored in the receiver's
    /// field `name` (called without the receiver), or else the method `name` of the module of
    /// the receiver's type (called with the receiver first).
    fn method_target(&mut self, receiver: Value, name: &str) -> Result<Method, Fatal> {
        if let Value::Data(data) = &receiver
            && let Some(field) = data.field(name)
        {
            return match function_target(field) {
                Some(_) => Ok(Method::Field(field.clone())),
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
        match module {
            Some(Methods::Native(module)) => {
                if let Some(native) = module.function(name).filter(|function| function.method) {
                    return Ok(Method::Native(native, receiver));
                }
            }
            Some(Methods::Project(id)) => {
                let module = &self.program.modules[id as usize];
                if let Some(&function) = module.functions.get(name)
                    && self.program.functions[function as usize].method
                {
                    if id != self.module && !module.public.contains(name) {
                        return Err(Fatal::type_error(format!(
                            "method `{name}` is private to module `{}`",
                            module.path
                        )));
                    }
                    return Ok(Method::Function(function, receiver));
                }
            }
            None => {}
        }
        Err(Fatal::type_error(format!(
            "a value of type {} has no method `{name}`",
            receiver.type_name()
        )))
    }

    /// A function value: closures for top-level functions are created once per run.
    fn function_value(&mut self, id: FunctionId) -> Value {
        if let Some(value) = &self.function_values[id as usize] {
            return value.clone();
        }
        self.new_function_value(id)
    }

    #[cold]
    #[inline(never)]
    fn new_function_value(&mut self, id: FunctionId) -> Value {
        let value = Value::Function(Rc::new(Function::Closure(Closure {
            code: self.handles[id as usize].clone(),
            captured: self.no_captures.clone(),
        })));
        self.function_values[id as usize] = Some(value.clone());
        value
    }

    // ----- Matching -------------------------------------------------------------------------

    /// The subjects of `m` from `next` on, then the body of the first arm that matches (in
    /// tail position: no continuation is pushed for it).
    fn subjects(&mut self, m: &'p Match, mut next: usize) -> R<Step<'p>> {
        while let Some(subject) = m.subjects.get(next) {
            next += 1;
            match self.quick(subject)? {
                Some(value) => {
                    if m.subjects.len() == 1 {
                        return self.select_arm_of(m, value);
                    }
                    self.stack.push(value);
                }
                None => {
                    let next = next as u32;
                    return self.descend(Kont::Subjects { m, next }, subject);
                }
            }
        }
        self.select_arm(m)
    }

    /// The value of the subject `next - 1` of `m`, then the following subjects.
    fn subject(&mut self, m: &'p Match, next: usize, value: Value) -> R<Step<'p>> {
        if m.subjects.len() == 1 {
            return self.select_arm_of(m, value);
        }
        self.stack.push(value);
        self.subjects(m, next)
    }

    /// Selects the arm of a `match` with a single subject, writing its bindings to the frame.
    fn select_arm_of(&mut self, m: &'p Match, value: Value) -> R<Step<'p>> {
        for arm in &m.arms {
            match self.matches(&arm.patterns[0], &value) {
                Ok(true) => return self.eval(&arm.body),
                Ok(false) => {}
                Err(fatal) => return self.fail(fatal, m.span),
            }
        }
        // The checker rejects a `match` that misses a case (decision 0020): a safety net.
        let message = format!("no arm of this `match` matches {}", short_show(&value));
        self.fail(Fatal::type_error(message), m.span)
    }

    /// Selects the arm of a `match` whose subjects are the top values of the stack, writing
    /// its bindings to the frame.
    #[inline(never)]
    fn select_arm(&mut self, m: &'p Match) -> R<Step<'p>> {
        let at = self.stack.len() - m.subjects.len();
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
                return self.eval(&arm.body);
            }
        }
        // The checker rejects a `match` that misses a case (decision 0020): a safety net.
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
            Pattern::Pending(_) => Err(Fatal::type_error(
                "a constructor pattern was never resolved".to_string(),
            )),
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

    // ----- Standard library functions run by the machine -------------------------------------

    /// Starts `function`, whose arguments are at `stack[at..]` (checked for number).
    #[inline(never)]
    fn start_loop(&mut self, call: &'p Call, function: Loop, at: usize) -> R<Step<'p>> {
        let f = self.pop();
        match function {
            Loop::MapSome | Loop::MapOk | Loop::MapError => {
                let wrapped = self.pop();
                let inner = match function {
                    Loop::MapSome => wrapped.as_option().map(|value| value.cloned()),
                    Loop::MapOk => wrapped.as_result().map(|value| value.ok().cloned()),
                    _ => wrapped.as_result().map(|value| value.err().cloned()),
                };
                match inner {
                    Ok(Some(value)) => {
                        self.konts.push(Kont::Wrap(function));
                        self.stack.push(value);
                        match self.call_back(call, &f, at)? {
                            Callback::Called(step) => Ok(step),
                            Callback::Done(value) => Ok(Step::Value(value)),
                        }
                    }
                    Ok(None) => Ok(Step::Value(wrapped)),
                    Err(fatal) => self.fail(fatal, call.span),
                }
            }
            _ => {
                // The state of a list loop: the items, the function, the result so far and
                // the current item.
                let initial = match function {
                    Loop::Fold => self.pop(),
                    Loop::Map | Loop::Filter => Value::List(imbl::Vector::new()),
                    _ => EMPTY,
                };
                let items = self.pop();
                if let Err(fatal) = items.as_list() {
                    return self.fail(fatal, call.span);
                }
                self.stack.extend([items, f, initial, EMPTY]);
                self.loop_next(call, function, 0)
            }
        }
    }

    /// Calls the function of a list loop on the items from `next` on, or finishes the loop.
    /// Callbacks that need no machine (natives, [quick](is_quick_body) bodies) run here, in a
    /// loop; the first one that does is left to the machine, and [`Kont::Loop`] resumes the
    /// loop with its result.
    fn loop_next(&mut self, call: &'p Call, function: Loop, mut next: usize) -> R<Step<'p>> {
        let state = self.stack.len() - 4;
        loop {
            let item = match &self.stack[state] {
                Value::List(items) => items.get(next).cloned(),
                _ => None,
            };
            let Some(item) = item else {
                let result = std::mem::replace(&mut self.stack[state + 2], EMPTY);
                self.stack.truncate(state);
                return Ok(Step::Value(match function {
                    Loop::Each => Value::unit(),
                    Loop::Find => Value::none(),
                    _ => result,
                }));
            };
            next += 1;
            let f = self.stack[state + 1].clone();
            let at = self.stack.len();
            match function {
                Loop::Fold => {
                    let acc = std::mem::replace(&mut self.stack[state + 2], EMPTY);
                    self.stack.extend([acc, item]);
                }
                Loop::Filter | Loop::Find => {
                    self.stack[state + 3] = item.clone();
                    self.stack.push(item);
                }
                _ => self.stack.push(item),
            }
            let kont = Kont::Loop {
                call,
                function,
                next: next as u32,
            };
            self.konts.push(kont);
            match self.call_back(call, &f, at)? {
                Callback::Called(step) => return Ok(step),
                Callback::Done(value) => {
                    self.konts.pop();
                    if let Some(step) = self.loop_apply(call, function, value)? {
                        return Ok(step);
                    }
                }
            }
        }
    }

    /// The result of the function of a list loop on the item `next - 1`, then the next items.
    fn loop_result(
        &mut self,
        call: &'p Call,
        function: Loop,
        next: usize,
        value: Value,
    ) -> R<Step<'p>> {
        match self.loop_apply(call, function, value)? {
            Some(step) => Ok(step),
            None => self.loop_next(call, function, next),
        }
    }

    /// Takes the result of the function of a list loop on the current item into account. Only
    /// `find` can finish early, with the step returned.
    fn loop_apply(&mut self, call: &'p Call, function: Loop, value: Value) -> R<Option<Step<'p>>> {
        let state = self.stack.len() - 4;
        match function {
            Loop::Map => {
                if let Value::List(items) = &mut self.stack[state + 2] {
                    items.push_back(value);
                }
            }
            Loop::Filter | Loop::Find => {
                let keep = match value.as_bool() {
                    Ok(keep) => keep,
                    Err(fatal) => return self.fail(fatal, call.span),
                };
                if keep {
                    let item = std::mem::replace(&mut self.stack[state + 3], EMPTY);
                    if function == Loop::Find {
                        self.stack.truncate(state);
                        return Ok(Some(Step::Value(Value::some(item))));
                    }
                    if let Value::List(items) = &mut self.stack[state + 2] {
                        items.push_back(item);
                    }
                }
            }
            Loop::Fold => self.stack[state + 2] = value,
            _ => {}
        }
        Ok(None)
    }

    /// Calls the function value `f` for the standard library function `call`, with the
    /// arguments at `stack[at..]`. When the call needs the machine, the continuation already
    /// pushed receives the result.
    fn call_back(&mut self, call: &'p Call, f: &Value, at: usize) -> R<Callback<'p>> {
        let count = self.stack.len() - at;
        match function_target(f) {
            None => self.fail(not_callable(f), call.span),
            Some(Target::Native(native)) => {
                if count != native.arity {
                    return self.fail(native_arity_error(native, count), call.span);
                }
                let args = self.stack.split_off(at);
                match (native.function)(self, args) {
                    Ok(value) => Ok(Callback::Done(value)),
                    Err(fatal) => Err(self.native_failed(fatal, call.span)),
                }
            }
            Some(Target::Function(id, captured)) => {
                let program = self.program;
                let def = &program.functions[id as usize];
                if count != def.arity as usize {
                    let fatal = arity_error(&def.name, def.arity as usize, count);
                    return self.fail(fatal, call.span);
                }
                if is_quick_body(&def.body) {
                    return self
                        .quick_call(id, captured, at, Some(call.span))
                        .map(Callback::Done);
                }
                self.call_function(id, captured, at, call.span)
                    .map(Callback::Called)
            }
        }
    }

    /// Runs the function `id`, whose arguments are at `stack[at..]` and whose body is
    /// [quick](is_quick_body), on the spot: it calls nothing. `site` is where it was called,
    /// when a call of the program called it (not a native function), for the stack trace.
    fn quick_call(
        &mut self,
        id: FunctionId,
        captured: Option<Rc<[Value]>>,
        at: usize,
        site: Option<Span>,
    ) -> R<Value> {
        let (caller_base, caller_module, caller_code) = (self.base, self.module, self.code);
        let body = self.enter(id, captured, at);
        let result = self.quick(body);
        self.stack.truncate(at);
        self.base = caller_base;
        self.module = caller_module;
        self.code = caller_code;
        match result {
            Ok(Some(value)) | Err(Ctrl::Return(value)) => Ok(value),
            Err(Ctrl::Fatal(mut fatal)) => {
                fatal.trace.start(Code::function(id));
                if let Some(span) = site {
                    fatal.trace.push(caller_code, caller_module, span);
                }
                Err(Ctrl::Fatal(fatal))
            }
            Ok(None) => unreachable!("the body is quick"),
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
                let program = self.program;
                let def = &program.functions[id as usize];
                if args.len() != def.arity as usize {
                    return Err(arity_error(&def.name, def.arity as usize, args.len()));
                }
                if self.depth >= self.max_depth || self.callbacks >= self.max_callback_depth {
                    return Err(Fatal::new("stack overflow"));
                }
                let base = self.stack.len();
                self.stack.extend(args);
                self.callbacks += 1;
                let result = self.start(base, id, captured);
                self.callbacks -= 1;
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

    fn fakes(&mut self) -> &mut Fakes {
        &mut self.fakes
    }

    fn call_function(&mut self, function: u32, args: Vec<Value>) -> Result<Value, Fatal> {
        let function = self.function_value(function);
        self.call_value(&function, args)
    }

    fn constructor_count(&self, type_name: &str) -> usize {
        match self.cases.get(type_name) {
            Some(&count) => count,
            None => stdlib::native_constructor_count(type_name),
        }
    }
}

/// Whether `expr` is evaluated without evaluating anything else: a local, a literal, a
/// function or a lambda (which only copies locals).
fn is_leaf(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Local(_)
            | Expr::Literal(_)
            | Expr::Function(_)
            | Expr::Native(_)
            | Expr::NativeConstant(_)
            | Expr::Lambda(_)
    )
}

/// Whether [`Interp::quick`] always computes `expr` (constants aside, which may need
/// evaluating).
fn is_quick_body(expr: &Expr) -> bool {
    match expr {
        Expr::Binary(binary) => is_leaf(&binary.left) && is_leaf(&binary.right),
        Expr::Field(field) => is_leaf(&field.target),
        Expr::Construct(construct) => construct.fields.iter().all(is_leaf),
        Expr::Not(unary) => is_leaf(&unary.operand),
        other => is_leaf(other),
    }
}

/// The method name of a method call.
fn method_name(call: &Call) -> &str {
    match &call.callee {
        Callee::Method(name) => name,
        _ => "",
    }
}

fn native_value(native: &'static NativeFunction) -> Value {
    Value::Function(Rc::new(Function::Native(native)))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuations_stay_small() {
        assert!(std::mem::size_of::<Kont<'_>>() <= 24);
    }
}
