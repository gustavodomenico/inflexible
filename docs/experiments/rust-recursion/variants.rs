// Throwaway prototype: how recursion behaves in Rust code shaped like compiler output.
// usage: rec <variant> <n> <stack_mib (0 = main thread)>
use std::hint::black_box;
use std::rc::Rc;
use std::time::Instant;

// ---------- A. naive translation ----------
fn sum_to_tail_a(n: i64, total: i64) -> i64 {
    match n {
        0 => total,
        _ => sum_to_tail_a(n - 1, total + n),
    }
}
fn sum_to_non_a(n: i64) -> i64 {
    match n {
        0 => 0,
        _ => n + sum_to_non_a(n - 1),
    }
}
fn is_even_a(n: i64) -> bool {
    match n {
        0 => true,
        _ => is_odd_a(n - 1),
    }
}
fn is_odd_a(n: i64) -> bool {
    match n {
        0 => false,
        _ => is_even_a(n - 1),
    }
}

// A': same, with overflow-checked arithmetic (what a compiler for an overflow-checked Int would emit,
// and it also stops LLVM from rewriting the non-tail sum into an accumulator loop / closed form).
fn sum_to_tail_a_chk(n: i64, total: i64) -> i64 {
    match n {
        0 => total,
        _ => sum_to_tail_a_chk(n - 1, total.checked_add(n).expect("integer overflow")),
    }
}
fn sum_to_non_a_chk(n: i64) -> i64 {
    match n {
        0 => 0,
        _ => n.checked_add(sum_to_non_a_chk(n - 1)).expect("integer overflow"),
    }
}

// ---------- B. self tail call -> loop ----------
fn sum_to_tail_b(mut n: i64, mut total: i64) -> i64 {
    loop {
        match n {
            0 => return total,
            _ => {
                let (n2, total2) = (n - 1, total + n); // evaluate all args first
                n = n2;
                total = total2;
                continue;
            }
        }
    }
}

fn sum_to_tail_b_chk(mut n: i64, mut total: i64) -> i64 {
    loop {
        match n {
            0 => return total,
            _ => {
                let (n2, total2) = (n - 1, total.checked_add(n).expect("integer overflow"));
                n = n2;
                total = total2;
            }
        }
    }
}

// A with the functions kept out of line (bodies in a real program are not this tiny).
#[inline(never)]
fn is_even_nv(n: i64) -> bool {
    match n {
        0 => true,
        _ => is_odd_nv(n - 1),
    }
}
#[inline(never)]
fn is_odd_nv(n: i64) -> bool {
    match n {
        0 => false,
        _ => is_even_nv(n - 1),
    }
}

// ---------- C. trampoline ----------
// C1: generic shape, a pending call is a function pointer plus its arguments.
enum StepSum {
    Done(i64),
    Call(i64, i64),
}
fn sum_to_step(n: i64, total: i64) -> StepSum {
    match n {
        0 => StepSum::Done(total),
        _ => StepSum::Call(n - 1, total + n),
    }
}
#[inline(never)]
fn sum_to_step_nv(n: i64, total: i64) -> StepSum {
    match n {
        0 => StepSum::Done(total),
        _ => StepSum::Call(n - 1, total.checked_add(n).expect("integer overflow")),
    }
}
fn run_sum_chk(mut n: i64, mut total: i64) -> i64 {
    loop {
        match sum_to_step_nv(n, total) {
            StepSum::Done(v) => return v,
            StepSum::Call(a, b) => {
                n = a;
                total = b;
            }
        }
    }
}
fn run_sum(mut n: i64, mut total: i64) -> i64 {
    loop {
        match sum_to_step(n, total) {
            StepSum::Done(v) => return v,
            StepSum::Call(a, b) => {
                n = a;
                total = b;
            }
        }
    }
}

// C2: mutual recursion, enum of pending calls (one variant per function in the cycle).
enum Step {
    Done(bool),
    IsEven(i64),
    IsOdd(i64),
}
#[inline(never)]
fn is_even_t(n: i64) -> Step {
    match n {
        0 => Step::Done(true),
        _ => Step::IsOdd(n - 1),
    }
}
#[inline(never)]
fn is_odd_t(n: i64) -> Step {
    match n {
        0 => Step::Done(false),
        _ => Step::IsEven(n - 1),
    }
}
fn run(mut step: Step) -> bool {
    loop {
        step = match step {
            Step::Done(v) => return v,
            Step::IsEven(n) => is_even_t(n),
            Step::IsOdd(n) => is_odd_t(n),
        };
    }
}

// C3: function-pointer trampoline (closer to calls through function values).
enum StepFp {
    Done(bool),
    Call(fn(i64) -> StepFp, i64),
}
#[inline(never)]
fn is_even_f(n: i64) -> StepFp {
    match n {
        0 => StepFp::Done(true),
        _ => StepFp::Call(is_odd_f, n - 1),
    }
}
#[inline(never)]
fn is_odd_f(n: i64) -> StepFp {
    match n {
        0 => StepFp::Done(false),
        _ => StepFp::Call(is_even_f, n - 1),
    }
}
fn run_fp(mut step: StepFp) -> bool {
    loop {
        match step {
            StepFp::Done(v) => return v,
            StepFp::Call(f, n) => step = f(n),
        }
    }
}

// ---------- D. dynamic values behind Rc ----------
#[allow(dead_code)]
enum Value {
    Int(i64),
    Bool(bool),
    Str(String),
    Unit,
}
type V = Rc<Value>;
fn int(n: i64) -> V {
    Rc::new(Value::Int(n))
}
fn as_int(v: &V) -> i64 {
    match &**v {
        Value::Int(n) => *n,
        _ => unreachable!(),
    }
}
fn sum_to_non_d(n: V) -> V {
    match &*n {
        Value::Int(0) => int(0),
        Value::Int(k) => {
            let rest = sum_to_non_d(int(k - 1));
            int(k + as_int(&rest))
        }
        _ => unreachable!(),
    }
}
fn sum_to_tail_d(mut n: V, mut total: V) -> V {
    loop {
        match &*n {
            Value::Int(0) => return total,
            Value::Int(k) => {
                let n2 = int(k - 1);
                let t2 = int(as_int(&total) + k);
                n = n2;
                total = t2;
            }
            _ => unreachable!(),
        }
    }
}
// D3: dynamic value + trampoline, for the mutual recursion
enum StepD {
    Done(V),
    Call(fn(V) -> StepD, V),
}
fn is_even_d(n: V) -> StepD {
    match &*n {
        Value::Int(0) => StepD::Done(Rc::new(Value::Bool(true))),
        Value::Int(k) => StepD::Call(is_odd_d, int(k - 1)),
        _ => unreachable!(),
    }
}
fn is_odd_d(n: V) -> StepD {
    match &*n {
        Value::Int(0) => StepD::Done(Rc::new(Value::Bool(false))),
        Value::Int(k) => StepD::Call(is_even_d, int(k - 1)),
        _ => unreachable!(),
    }
}
fn run_d(mut s: StepD) -> V {
    loop {
        match s {
            StepD::Done(v) => return v,
            StepD::Call(f, a) => s = f(a),
        }
    }
}

fn go(variant: &str, n: i64) -> String {
    let n = black_box(n);
    match variant {
        "a_tail" => sum_to_tail_a(n, 0).to_string(),
        "a_non" => sum_to_non_a(n).to_string(),
        "a_tail_chk" => sum_to_tail_a_chk(n, 0).to_string(),
        "a_non_chk" => sum_to_non_a_chk(n).to_string(),
        "b_tail_chk" => sum_to_tail_b_chk(n, 0).to_string(),
        "c_sum_chk" => run_sum_chk(n, 0).to_string(),
        "a_even_nv" => is_even_nv(n).to_string(),
        "a_even" => is_even_a(n).to_string(),
        "b_tail" => sum_to_tail_b(n, 0).to_string(),
        "c_sum" => run_sum(n, 0).to_string(),
        "c_even" => run(Step::IsEven(n)).to_string(),
        "c_even_fp" => run_fp(StepFp::Call(is_even_f, n)).to_string(),
        "d_non" => as_int(&sum_to_non_d(int(n))).to_string(),
        "d_tail" => as_int(&sum_to_tail_d(int(n), int(0))).to_string(),
        "d_even" => match &*run_d(StepD::Call(is_even_d, int(n))) {
            Value::Bool(b) => b.to_string(),
            _ => unreachable!(),
        },
        _ => panic!("unknown variant"),
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let variant = a[1].clone();
    let n: i64 = a[2].replace('_', "").parse().unwrap();
    let mib: usize = a[3].parse().unwrap();
    let work = move || {
        let t = Instant::now();
        let r = go(&variant, n);
        println!("{variant} n={n} result={r} time_ms={:.1}", t.elapsed().as_secs_f64() * 1e3);
    };
    if mib == 0 {
        work();
    } else {
        std::thread::Builder::new()
            .stack_size(mib << 20)
            .spawn(work)
            .unwrap()
            .join()
            .unwrap();
    }
}
