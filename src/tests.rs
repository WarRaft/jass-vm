//! The VM on programs made by hand (JASS compiled to them is wc3-build's
//! to test): what it does, what's saved, what the verifier refuses.

use super::vm::*;
use std::rc::Rc;

#[derive(Default)]
struct Mock {
    printed: Vec<String>,
    held: Vec<(u32, bool)>,
    executed: Vec<u32>,
}

impl Host for Mock {
    fn native(&mut self, vm: &Vm, n: u32, args: Vec<Value>) -> Result<Value, Stop> {
        let name = vm.program.natives[n as usize].name.clone();
        Ok(match (name.as_str(), &args[..]) {
            ("Print", [Value::Str(s)]) => {
                self.printed.push(s.as_deref().map_or("(null)".into(), |b| String::from_utf8_lossy(b).into_owned()));
                Value::Unset
            }
            ("I2S", [Value::Int(i)]) => Value::Str(Some(i.to_string().as_bytes().into())),
            ("Unit", []) => Value::Handle(0x100001),
            ("Sleep", _) => return Err(Stop::Sleep(Value::Bool(true))),
            ("Stop", _) => return Err(Stop::Abort),
            ("Liar", _) => Value::Int(1),
            (n, a) => panic!("{n}{a:?}"),
        })
    }

    fn execute(&mut self, vm: &Vm, f: u32) -> Result<(), Stop> {
        self.executed.push(f);
        let mut t = vm.thread(f, Vec::new(), self);
        vm.run(&mut t, self, 1000);
        Ok(())
    }

    fn handle(&mut self, id: u32, hold: bool) {
        self.held.push((id, hold));
    }
}

const PRINT: u32 = 0;
const I2S: u32 = 1;
const UNIT: u32 = 2;
const SLEEP: u32 = 3;
const STOP: u32 = 4;
const LIAR: u32 = 5;

fn natives() -> Vec<Native> {
    let n = |name: &str, params: Vec<Ty>, returns| Native { name: name.into(), params, returns };
    vec![
        n("Print", vec![Ty::Str], Ty::Nothing),
        n("I2S", vec![Ty::Int], Ty::Str),
        n("Unit", vec![], Ty::Handle),
        n("Sleep", vec![], Ty::Bool),
        n("Stop", vec![], Ty::Nothing),
        // Says it gives a string, gives an integer.
        n("Liar", vec![], Ty::Str),
    ]
}

fn func(name: &str, params: Vec<Ty>, returns: Ty, regs: Vec<Ty>, vars: u16, code: Vec<Op>) -> Function {
    let lines = (1..=code.len() as u32).collect();
    Function { name: name.into(), params, returns, regs, vars, arrays: Vec::new(), code, lines, file: String::new(), names: Vec::new() }
}

/// `functions` after an empty init (function 0), with the natives.
fn program(functions: Vec<Function>) -> Program {
    let mut p = Program { natives: natives(), ..Default::default() };
    p.functions.push(func("init", vec![], Ty::Nothing, vec![], 0, vec![Op::Return]));
    p.functions.extend(functions);
    p
}

/// Written, read back (verified), the same.
fn checked(p: Program) -> Rc<Program> {
    let bytes = p.write();
    let q = Program::read(&bytes).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(q.write(), bytes);
    Rc::new(q)
}

/// Function `f` run: what it printed and how it ended.
fn run(p: Rc<Program>, f: u32) -> (Mock, Outcome) {
    let vm = Vm::new(p, IEEE);
    let mut host = Mock::default();
    let mut t = vm.thread(f, Vec::new(), &mut host);
    let r = vm.run(&mut t, &mut host, 10000);
    (host, r)
}

use Ty::{Bool as B, Handle as H, Int as I, Real as R, Str as S};

/// The integer in `r` printed, through register `t` (a string).
fn print_int(r: Reg, t: Reg) -> [Op; 2] {
    [Op::Native { n: I2S, args: r, d: t }, Op::Native { n: PRINT, args: t, d: NONE }]
}

#[test]
fn arithmetic_jumps_and_calls() {
    // fact(n): n <= 1 ? 1 : n * fact(n - 1)
    let fact = func(
        "fact",
        vec![I],
        I,
        vec![I, I, B, I],
        1,
        vec![
            Op::Int { d: 1, v: 1 },
            Op::Binary { op: Bin::LeI, d: 2, a: 0, b: 1 },
            Op::JumpIfNot { c: 2, to: 4 },
            Op::ReturnValue { s: 1 },
            Op::Binary { op: Bin::SubI, d: 3, a: 0, b: 1 },
            Op::Call { f: 1, args: 3, d: 3 },
            Op::Binary { op: Bin::MulI, d: 3, a: 0, b: 3 },
            Op::ReturnValue { s: 3 },
        ],
    );
    let mut code = vec![Op::Int { d: 0, v: 10 }, Op::Call { f: 1, args: 0, d: 0 }];
    code.extend(print_int(0, 3));
    code.extend([Op::Int { d: 0, v: i32::MAX }, Op::Int { d: 1, v: 1 }, Op::Binary { op: Bin::AddI, d: 0, a: 0, b: 1 }]);
    code.extend(print_int(0, 3));
    code.extend([Op::Int { d: 0, v: -7 }, Op::Int { d: 1, v: 2 }, Op::Binary { op: Bin::DivI, d: 0, a: 0, b: 1 }]);
    code.extend(print_int(0, 3));
    // 0.5 + 0.5 == 1.0005 (under 0.001), != by bits.
    code.extend([
        Op::Real { d: 2, r: 0 },
        Op::Binary { op: Bin::AddR, d: 2, a: 2, b: 2 },
        Op::Real { d: 4, r: 1 },
        Op::Binary { op: Bin::Eq(Cmp::Real), d: 5, a: 2, b: 4 },
        Op::JumpIfNot { c: 5, to: 0 },
        Op::Binary { op: Bin::Ne(Cmp::Real), d: 5, a: 2, b: 4 },
        Op::JumpIfNot { c: 5, to: 0 },
        Op::Str { d: 3, s: 0 },
        Op::Native { n: PRINT, args: 3, d: NONE },
        Op::Return,
    ]);
    let mut p = program(vec![fact, func("main", vec![], Ty::Nothing, vec![I, I, R, S, R, B], 6, code)]);
    p.strings.push(b"reals"[..].into());
    p.reals = vec![[0, 5, 10], [1, 5, 10000]];
    let (h, r) = run(checked(p), 2);
    assert_eq!(r, Outcome::Done(Value::Unset));
    assert_eq!(h.printed, ["3628800", "-2147483648", "-3", "reals"]);
}

#[test]
fn faults_as_the_games() {
    let main = |regs, code: Vec<Op>| program(vec![func("main", vec![], Ty::Nothing, regs, 2, code)]);
    // A variable read before it's set: code 6, at its line.
    let (_, r) = run(checked(main(vec![I, S], vec![Op::Null { d: 1 }, Op::Native { n: I2S, args: 0, d: 1 }, Op::Return])), 1);
    assert_eq!(r, Outcome::Fault(Fault::Unset { function: "main".into(), line: 2 }));
    let (_, r) = run(checked(main(vec![I, I], vec![Op::Int { d: 0, v: 1 }, Op::Int { d: 1, v: 0 }, Op::Binary { op: Bin::DivI, d: 0, a: 0, b: 1 }, Op::Return])), 1);
    assert!(matches!(r, Outcome::Fault(Fault::DivisionByZero { line: 3, .. })), "{r:?}");
    let (_, r) = run(checked(main(vec![I, I], vec![Op::Jump { to: 0 }])), 1);
    assert_eq!(r, Outcome::Limit);
    let (h, r) = run(checked(main(vec![I, S], vec![Op::Native { n: STOP, args: 0, d: NONE }, Op::Null { d: 1 }, Op::Return])), 1);
    assert_eq!((h.printed.len(), r), (0, Outcome::Aborted));
    // A native giving another type than it says: the thread ends, nothing
    // panics.
    let (_, r) = run(checked(main(vec![I, S], vec![Op::Native { n: LIAR, args: 0, d: 1 }, Op::Return])), 1);
    assert!(matches!(r, Outcome::Fault(Fault::Kind { .. })), "{r:?}");
}

#[test]
fn handles_held_by_variables_not_temporaries() {
    // take(p): local l = p
    let take = func("take", vec![H], Ty::Nothing, vec![H, H], 2, vec![Op::Move { d: 1, s: 0 }, Op::Return]);
    // main: u (its one variable) = Unit(); g = u; g = u; take(u) (through
    // a temporary: not held); ga[2] = u; ga[2] = null; u = null.
    let main = func(
        "main",
        vec![],
        Ty::Nothing,
        vec![H, I, H, H],
        1,
        vec![
            Op::Native { n: UNIT, args: 0, d: 0 },
            Op::SetGlobal { g: 0, s: 0 },
            Op::SetGlobal { g: 0, s: 0 },
            Op::Move { d: 2, s: 0 },
            Op::Call { f: 1, args: 2, d: NONE },
            Op::Int { d: 1, v: 2 },
            Op::SetGlobalArray { g: 1, i: 1, s: 0 },
            Op::Null { d: 3 },
            Op::SetGlobalArray { g: 1, i: 1, s: 3 },
            Op::Move { d: 0, s: 3 },
            Op::Return,
        ],
    );
    let mut p = program(vec![take, main]);
    p.globals = vec![Global { name: "g".into(), ty: H, array: false, size: 0 }, Global { name: "ga".into(), ty: H, array: true, size: 0 }];
    let p = checked(p);
    let u = 0x100001;
    for leak in [true, false] {
        let vm = Vm::new(p.clone(), IEEE);
        vm.leak_locals.set(leak);
        let mut h = Mock::default();
        let mut t = vm.thread(2, Vec::new(), &mut h);
        assert_eq!(vm.run(&mut t, &mut h, 10000), Outcome::Done(Value::Unset));
        // u, g, take's p and l; p let go on return, l too unless the
        // game's leak is kept; ga[2] held and let go; u let go.
        let take_returns: &[(u32, bool)] = if leak { &[(u, false)] } else { &[(u, false), (u, false)] };
        let want: Vec<(u32, bool)> = [&[(u, true), (u, true), (u, true), (u, true)][..], take_returns, &[(u, true), (u, false), (u, false)]].concat();
        assert_eq!(h.held, want, "leak {leak}");
    }
}

/// A local array's handles let go on return, and a thread's that won't
/// go on (`Vm::end`): none of either with the game's leak kept.
#[test]
fn locals_let_go_on_return_and_end() {
    // f: a[1] = Unit(); return. g: l = Unit(); Sleep().
    let mut f = func("f", vec![], Ty::Nothing, vec![I, H], 0, vec![Op::Native { n: UNIT, args: 0, d: 1 }, Op::Int { d: 0, v: 1 }, Op::SetLocalArray { a: 0, i: 0, s: 1 }, Op::Return]);
    f.arrays = vec![H];
    let g = func("g", vec![], Ty::Nothing, vec![H, B], 1, vec![Op::Native { n: UNIT, args: 0, d: 0 }, Op::Native { n: SLEEP, args: 0, d: 1 }, Op::Return]);
    let p = checked(program(vec![f, g]));
    let u = 0x100001;
    for leak in [true, false] {
        let vm = Vm::new(p.clone(), IEEE);
        vm.leak_locals.set(leak);
        let mut h = Mock::default();
        let mut t = vm.thread(1, Vec::new(), &mut h);
        assert_eq!(vm.run(&mut t, &mut h, 100), Outcome::Done(Value::Unset));
        let mut t = vm.thread(2, Vec::new(), &mut h);
        assert_eq!(vm.run(&mut t, &mut h, 100), Outcome::Slept);
        vm.end(t, &mut h);
        let want: &[(u32, bool)] = if leak { &[(u, true), (u, true)] } else { &[(u, true), (u, false), (u, true), (u, false)] };
        assert_eq!(h.held, want, "leak {leak}");
    }
}

/// Classes: `Node` (a field `next`, an array, a method `name` in slot 0),
/// `Leaf` extending it (its own `name`); `main` function 3.
fn classes() -> Program {
    let node = Ty::Object(0);
    let leaf = Ty::Object(1);
    let name = |n: &str, of: Ty, s: u32| func(n, vec![of], S, vec![of, S], 1, vec![Op::Str { d: 1, s }, Op::ReturnValue { s: 1 }]);
    let main = func(
        "main",
        vec![],
        Ty::Nothing,
        vec![node, node, leaf, I, S, I, node],
        4,
        vec![
            Op::New { d: 0, class: 0 },
            Op::New { d: 2, class: 1 },
            Op::Move { d: 1, s: 2 },
            // Leaf's name, called as Node's.
            Op::CallMethod { slot: 0, args: 1, d: 4 },
            Op::Native { n: PRINT, args: 4, d: NONE },
            Op::SetField { o: 0, i: 0, s: 1 },
            Op::Field { d: 6, o: 0, i: 0 },
            Op::Number { d: 3, o: 6 },
            Op::Native { n: I2S, args: 3, d: 4 },
            Op::Native { n: PRINT, args: 4, d: NONE },
            Op::Int { d: 5, v: 3 },
            Op::SetFieldArray { o: 1, a: 0, i: 5, s: 5 },
            Op::Native { n: SLEEP, args: 0, d: NONE },
            Op::Release { o: 0 },
            Op::New { d: 6, class: 0 },
            Op::Number { d: 3, o: 6 },
            Op::Native { n: I2S, args: 3, d: 4 },
            Op::Native { n: PRINT, args: 4, d: NONE },
            // Node(2) is the leaf: cast to Leaf, its array's 3rd.
            Op::Int { d: 3, v: 2 },
            Op::At { d: 6, family: 0, i: 3 },
            Op::Cast { d: 2, s: 6, class: 1 },
            Op::FieldArray { d: 3, o: 2, a: 0, i: 5 },
            Op::Native { n: I2S, args: 3, d: 4 },
            Op::Native { n: PRINT, args: 4, d: NONE },
            // The released object (number 0 now) at its old number: none,
            // whose field is instance 0's (vJASS's `Node(0).next`): set as
            // a Node's, read as a Leaf's (the field Node's), the leaf.
            Op::Int { d: 3, v: 0 },
            Op::At { d: 6, family: 0, i: 3 },
            Op::Field { d: 6, o: 6, i: 0 },
            Op::SetField { o: 6, i: 0, s: 1 },
            Op::Cast { d: 2, s: 6, class: 1 },
            Op::Field { d: 6, o: 2, i: 0 },
            Op::Number { d: 3, o: 6 },
            Op::Native { n: I2S, args: 3, d: 4 },
            Op::Native { n: PRINT, args: 4, d: NONE },
            // A method of none by its class: no class to have it.
            Op::CallMethod { slot: 0, args: 2, d: 4 },
            Op::Return,
        ],
    );
    let mut p = program(vec![name("Node.name", node, 0), name("Leaf.name", leaf, 1), main]);
    p.strings = vec![b"node"[..].into(), b"leaf"[..].into()];
    p.classes = vec![
        Class { name: "Node".into(), parent: None, family: 0, type_id: 1, fields: vec![node], arrays: vec![I], methods: vec![1] },
        Class { name: "Leaf".into(), parent: Some(0), family: 0, type_id: 2, fields: vec![node], arrays: vec![I], methods: vec![2] },
    ];
    p.families = 1;
    p
}

#[test]
fn objects_saved_as_they_wait_and_loaded() {
    let p = checked(classes());
    let vm = Vm::new(p.clone(), IEEE);
    let mut host = Mock::default();
    let mut t = vm.thread(3, Vec::new(), &mut host);
    assert_eq!(vm.run(&mut t, &mut host, 1000), Outcome::Slept);
    assert_eq!(host.printed, ["leaf", "2"]);
    let mut w = Vec::new();
    vm.save(&[&t], &mut w);
    let vm2 = Vm::new(p.clone(), IEEE);
    let mut r = saved::Reader(&w);
    let mut t = vm2.load(&mut r).unwrap().pop().unwrap();
    assert!(r.0.is_empty());
    let r = vm2.run(&mut t, &mut host, 1000);
    // Number 1 given again; the leaf found by its number; instance 0's
    // field; a null's method.
    assert_eq!(host.printed, ["leaf", "2", "1", "3", "2"]);
    assert!(matches!(r, Outcome::Fault(Fault::Null { .. })), "{r:?}");
    // A save cut, or not of this program: refused.
    let vm3 = Vm::new(p, IEEE);
    assert!(vm3.load(&mut saved::Reader(&w[..w.len() - 2])).is_err());
    let mut bad = w.clone();
    bad[4] = 7; // the first object's class
    assert!(vm3.load(&mut saved::Reader(&bad)).is_err());
}

#[test]
fn code_executed_and_sleep_values_kept() {
    let said = func("said", vec![], Ty::Nothing, vec![S], 1, vec![Op::Str { d: 0, s: 0 }, Op::Native { n: PRINT, args: 0, d: NONE }, Op::Return]);
    let main = func(
        "main",
        vec![],
        Ty::Nothing,
        vec![Ty::Code, B, S],
        3,
        vec![
            Op::Code { d: 0, f: 1 },
            Op::Execute { c: 0 },
            Op::Null { d: 0 },
            Op::Execute { c: 0 },
            Op::Native { n: SLEEP, args: 0, d: 1 },
            Op::JumpIfNot { c: 1, to: 0 },
            Op::Str { d: 2, s: 1 },
            Op::Native { n: PRINT, args: 2, d: NONE },
            Op::Return,
        ],
    );
    let mut p = program(vec![said, main]);
    p.strings = vec![b"said"[..].into(), b"woke"[..].into()];
    let vm = Vm::new(checked(p), IEEE);
    let mut host = Mock::default();
    let mut t = vm.thread(2, Vec::new(), &mut host);
    assert_eq!(vm.run(&mut t, &mut host, 1000), Outcome::Slept);
    assert_eq!((&host.printed[..], &host.executed[..]), (&["said".to_string()][..], &[1][..]));
    assert_eq!(vm.run(&mut t, &mut host, 1000), Outcome::Done(Value::Unset));
    assert_eq!(host.printed, ["said", "woke"]);
}

#[test]
fn the_verifier_refuses() {
    let refused = |p: Program, why: &str| {
        let e = Program::read(&p.write()).err().unwrap_or_else(|| panic!("passed: {why}"));
        assert!(e.contains(why), "{e} (wanted: {why})");
    };
    let main = |regs: Vec<Ty>, code| program(vec![func("main", vec![], Ty::Nothing, regs, 0, code)]);
    refused(main(vec![I], vec![Op::Real { d: 0, r: 0 }, Op::Return]), "no real 0");
    refused(main(vec![I], vec![Op::Int { d: 1, v: 0 }, Op::Return]), "no register 1");
    refused(main(vec![I], vec![Op::Int { d: 0, v: 0 }]), "runs off its end");
    refused(main(vec![I], vec![Op::Jump { to: 5 }]), "no operation 5");
    refused(main(vec![I], vec![Op::JumpIf { c: 0, to: 0 }, Op::Return]), "not a Bool");
    refused(main(vec![S], vec![Op::Str { d: 0, s: 0 }, Op::Return]), "no string 0");
    refused(main(vec![S], vec![Op::Native { n: I2S, args: 0, d: 0 }, Op::Return]), "not a Int");
    refused(main(vec![I], vec![Op::Native { n: PRINT, args: 0, d: NONE }, Op::Return]), "not a Str");
    refused(main(vec![S], vec![Op::Native { n: PRINT, args: 0, d: 0 }, Op::Return]), "a value of nothing kept");
    refused(main(vec![I], vec![Op::Global { d: 0, g: 0 }, Op::Return]), "no global 0");
    refused(main(vec![I], vec![Op::Field { d: 0, o: 0, i: 0 }, Op::Return]), "not an object");
    refused(main(vec![I], vec![Op::ReturnValue { s: 0 }]), "a value of a function returning nothing");
    // A child's method slot not as its parent's.
    let mut p = classes();
    p.functions[2].params.push(I);
    p.functions[2].regs.insert(1, I);
    refused(p, "isn't as its parent's");
    let mut p = classes();
    p.classes[0].parent = Some(1);
    refused(p, "its own parent");
    let mut p = classes();
    p.classes[1].fields = vec![I];
    refused(p, "aren't its first");
    // A leaf's array read from a node: the node hasn't it.
    let mut p = classes();
    p.functions[3].code[21] = Op::FieldArray { d: 3, o: 6, a: 1, i: 5 };
    refused(p, "has no array 1");
}

/// The lines a debugger is told, with the frames' depth.
#[derive(Default)]
struct Lines {
    told: Vec<(usize, u32)>,
}

impl Host for Lines {
    fn native(&mut self, _: &Vm, _: u32, _: Vec<Value>) -> Result<Value, Stop> {
        Ok(Value::Unset)
    }
    fn execute(&mut self, _: &Vm, _: u32) -> Result<(), Stop> {
        Ok(())
    }
    fn handle(&mut self, _: u32, _: bool) {}
    fn line(&mut self, vm: &Vm, t: &Thread) {
        let f = t.frames(&vm.program);
        self.told.push((f.len(), f[0].line));
    }
}

#[test]
fn a_debugger_is_told_each_statement() {
    // i = 0; loop: i = i + 1; exitwhen not (i < 3): lines 1 2 3 4, the
    // loop's jump back telling line 2 again.
    let mut f = func(
        "count",
        vec![],
        Ty::Nothing,
        vec![I, I, I, B],
        3,
        vec![
            Op::Int { d: 0, v: 0 },
            Op::Int { d: 1, v: 1 },
            Op::Int { d: 2, v: 3 },
            Op::Binary { op: Bin::AddI, d: 0, a: 0, b: 1 },
            Op::Binary { op: Bin::LtI, d: 3, a: 0, b: 2 },
            Op::JumpIfNot { c: 3, to: 7 },
            Op::Jump { to: 3 },
            Op::Return,
        ],
    );
    f.lines = vec![1, 1, 1, 2, 3, 3, 3, 4];
    f.file = "src/count.j".into();
    f.names = vec!["i".into(), "one".into(), "three".into()];
    let p = checked(program(vec![f]));
    assert_eq!(p.functions[1].file, "src/count.j");
    assert_eq!(p.functions[1].names[0], "i");
    let vm = Vm::new(p, IEEE);
    vm.debug.set(true);
    let mut host = Lines::default();
    let mut t = vm.thread(1, Vec::new(), &mut host);
    vm.run(&mut t, &mut host, 1000);
    assert_eq!(host.told.iter().map(|x| x.1).collect::<Vec<_>>(), [1, 2, 3, 2, 3, 2, 3, 4]);
}
