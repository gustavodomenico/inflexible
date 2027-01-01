//! Support for the unit tests of the stdlib modules: a [`Context`] that can call native
//! functions, and a few native functions to pass as arguments.

use std::cmp::Ordering;
use std::rc::Rc;

use imbl::Vector;

use crate::fake::Fakes;
use crate::fatal::Fatal;
use crate::host::{BufferedHost, Host};
use crate::native::{Context, NativeFunction, NativeModule};
use crate::value::{Function, Value};

/// A context that calls native functions directly and rejects closures.
#[derive(Default)]
pub struct TestContext {
    pub host: BufferedHost,
    pub fakes: Fakes,
}

impl Context for TestContext {
    fn call(&mut self, function: &Value, args: Vec<Value>) -> Result<Value, Fatal> {
        match function {
            Value::Function(function) => match &**function {
                Function::Native(native) => {
                    if args.len() != native.arity {
                        return Err(Fatal::type_error("wrong number of arguments"));
                    }
                    (native.function)(self, args)
                }
                Function::Closure(_) => Err(Fatal::type_error("closures are not supported here")),
            },
            other => Err(Fatal::type_error(format!(
                "expected a function, found {}",
                other.type_name()
            ))),
        }
    }

    fn host(&mut self) -> &mut dyn Host {
        &mut self.host
    }

    fn fakes(&mut self) -> &mut Fakes {
        &mut self.fakes
    }
}

/// Calls `module::name` with `args` in a fresh context.
pub fn call(module: &NativeModule, name: &str, args: Vec<Value>) -> Result<Value, Fatal> {
    call_in(&mut TestContext::default(), module, name, args)
}

/// Calls `module::name` with `args` in `ctx`.
pub fn call_in(
    ctx: &mut TestContext,
    module: &NativeModule,
    name: &str,
    args: Vec<Value>,
) -> Result<Value, Fatal> {
    let function = module
        .function(name)
        .unwrap_or_else(|| panic!("no function {}::{name}", module.name));
    assert_eq!(function.arity, args.len(), "{}::{name}", module.name);
    ctx.call(&native(function), args)
}

/// A native function as a value.
pub fn native(function: &'static NativeFunction) -> Value {
    Value::Function(Rc::new(Function::Native(function)))
}

pub fn ints(values: &[i64]) -> Value {
    Value::List(values.iter().map(|&n| Value::int(n)).collect())
}

pub fn strings(values: &[&str]) -> Value {
    Value::List(values.iter().map(|&text| Value::string(text)).collect())
}

pub fn list(values: Vec<Value>) -> Value {
    Value::List(Vector::from(values))
}

pub fn int(n: i64) -> Value {
    Value::int(n)
}

pub fn string(text: &str) -> Value {
    Value::string(text)
}

// ----- Native functions to pass as arguments --------------------------------------------------

/// `fn(n: Int) -> Int { n * 2 }`
pub static DOUBLE: NativeFunction = NativeFunction {
    module: "testing",
    name: "double",
    arity: 1,
    method: false,
    function: |_, args| Ok(Value::int(args[0].as_int()? * 2)),
};

/// `fn(n: Int) -> Bool { n % 2 == 0 }`
pub static IS_EVEN: NativeFunction = NativeFunction {
    module: "testing",
    name: "isEven",
    arity: 1,
    method: false,
    function: |_, args| {
        let n = args[0].as_int()?;
        Ok(Value::bool(n % 2 == 0.into()))
    },
};

/// `fn(acc: Int, n: Int) -> Int { acc * 10 + n }`: order-sensitive, to check fold's order.
pub static DIGITS: NativeFunction = NativeFunction {
    module: "testing",
    name: "digits",
    arity: 2,
    method: false,
    function: |_, args| Ok(Value::int(args[0].as_int()? * 10 + args[1].as_int()?)),
};

/// Compares two strings by length only, so equal-length strings test sort stability.
pub static BY_LENGTH: NativeFunction = NativeFunction {
    module: "testing",
    name: "byLength",
    arity: 2,
    method: false,
    function: |_, args| {
        let a = args[0].as_str()?.len();
        let b = args[1].as_str()?.len();
        Ok(Value::order(a.cmp(&b)))
    },
};

/// Compares two ints, but fails with a fatal error when either is 13.
pub static FAILS_ON_13: NativeFunction = NativeFunction {
    module: "testing",
    name: "failsOn13",
    arity: 2,
    method: false,
    function: |_, args| {
        let a = args[0].as_int()?;
        let b = args[1].as_int()?;
        if *a == 13.into() || *b == 13.into() {
            return Err(Fatal::new("unlucky"));
        }
        Ok(Value::order(a.cmp(b)))
    },
};

/// Prints its argument (a string) and returns Unit.
pub static PRINT: NativeFunction = NativeFunction {
    module: "testing",
    name: "print",
    arity: 1,
    method: false,
    function: |ctx, args| {
        let text = args[0].as_str()?;
        ctx.host().print(text);
        Ok(Value::unit())
    },
};

/// Returns a non-Order value, to check that wrong callback results are type errors.
pub static NOT_AN_ORDER: NativeFunction = NativeFunction {
    module: "testing",
    name: "notAnOrder",
    arity: 2,
    method: false,
    function: |_, _| Ok(Value::int(0)),
};

pub fn order(ordering: Ordering) -> Value {
    Value::order(ordering)
}
