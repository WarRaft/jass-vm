//! The VM: a program's bytecode run with explicit frames, so a thread
//! that waits (a native's sleep) is kept as it is and goes on later. The
//! game is reached through [`Host`]; nothing here knows Game.dll.
//!
//! Registers, not a stack: each function's values are numbered registers,
//! each of one type ([`Function::regs`]): its parameters, then its locals
//! (its variables, [`Function::vars`]), then the temporaries the compiler
//! wants. Each operation names the registers it reads and the one it
//! writes. A program is run only once [`crate::verify`] has passed it:
//! every register then holds a value of its type, every index is in its
//! range, so nothing here panics on a program's doing.
//!
//! What it does is the game's interpreter's (Game.dll 1.26a, `Interpret`
//! at 0x6F45E9D0, its handlers read one by one): integers wrap; reals are
//! the game's softfloat ([`Reals`]); `==` of reals is a difference under
//! 0.001, `!=` their bits; an integer or real divided by zero ends the
//! thread (code 7); a variable read before it's set ends it (code 6);
//! handles held by variables, arrays and parameters are counted (set: the
//! old one let go, the new one held, if they differ; a temporary isn't a
//! variable, as the game's registers aren't), and when a function returns
//! only its parameters let go (the game's leak of locals, kept).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// A string's bytes (the game's are bytes, not UTF-8 text); `None` the
/// null string.
pub type Str = Option<Rc<[u8]>>;

/// A register of a function.
pub type Reg = u16;

/// No register: a value not kept (a call's whose value isn't used).
pub const NONE: Reg = Reg::MAX;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i32),
    /// Its bits.
    Real(u32),
    Bool(bool),
    Str(Str),
    /// Its id; 0 null.
    Handle(u32),
    /// A function of the program; `None` null.
    Code(Option<u32>),
    /// An instance of a class (vJASS's struct); `None` null.
    Object(Option<Rc<Object>>),
    /// A variable not set yet.
    Unset,
}

/// An instance of a class: its fields (its parents' first) and arrays,
/// and its number in its family (what it is as an integer: vJASS's
/// `integer(this)`), 0 once it's destroyed.
pub struct Object {
    pub class: u32,
    fields: RefCell<Vec<Value>>,
    arrays: RefCell<Vec<Array>>,
    number: Cell<u32>,
}

impl Object {
    pub fn number(&self) -> u32 {
        self.number.get()
    }

    fn new(program: &Program, class: u32, number: u32) -> Object {
        let c = &program.classes[class as usize];
        Object {
            class,
            fields: RefCell::new(c.fields.iter().map(|t| t.zero()).collect()),
            arrays: RefCell::new(c.arrays.iter().map(|&t| Array::new(t)).collect()),
            number: Cell::new(number),
        }
    }
}

/// The same object, not one alike.
impl PartialEq for Object {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl std::fmt::Debug for Object {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "object {} of class {}", self.number.get(), self.class)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    Int,
    Real,
    Bool,
    Str,
    Code,
    Handle,
    /// An instance of the class or of one of its children.
    Object(u32),
    /// `nothing`.
    Nothing,
}

impl Ty {
    /// An array's element before it's set; a `null` of the type.
    pub fn zero(self) -> Value {
        match self {
            Ty::Int => Value::Int(0),
            Ty::Real => Value::Real(0),
            Ty::Bool => Value::Bool(false),
            Ty::Str => Value::Str(None),
            Ty::Code => Value::Code(None),
            Ty::Handle => Value::Handle(0),
            Ty::Object(_) => Value::Object(None),
            Ty::Nothing => Value::Unset,
        }
    }

    /// Whether `v` is a value of this type (an object's class aside), or
    /// not set yet.
    pub fn holds(self, v: &Value) -> bool {
        matches!(
            (self, v),
            (_, Value::Unset)
                | (Ty::Int, Value::Int(_))
                | (Ty::Real, Value::Real(_))
                | (Ty::Bool, Value::Bool(_))
                | (Ty::Str, Value::Str(_))
                | (Ty::Code, Value::Code(_))
                | (Ty::Handle, Value::Handle(_))
                | (Ty::Object(_), Value::Object(_))
        )
    }
}

/// What `==` and `!=` compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmp {
    Int,
    Real,
    Bool,
    Str,
    Handle,
    Code,
    /// The same object.
    Object,
}

/// An operation of one value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Un {
    I2R,
    NegI,
    NegR,
    Not,
}

/// An operation of two values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bin {
    AddI,
    AddR,
    Concat,
    SubI,
    SubR,
    MulI,
    MulR,
    DivI,
    DivR,
    ModI,
    Eq(Cmp),
    Ne(Cmp),
    LtI,
    LeI,
    GtI,
    GeI,
    LtR,
    LeR,
    GtR,
    GeR,
}

/// An operation: `d` the register written, the others read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Int { d: Reg, v: i32 },
    /// A real of the program's ([`Program::reals`]).
    Real { d: Reg, r: u32 },
    Bool { d: Reg, v: bool },
    /// A string of the program's.
    Str { d: Reg, s: u32 },
    /// `null` of the register's type (its zero).
    Null { d: Reg },
    Code { d: Reg, f: u32 },
    Move { d: Reg, s: Reg },
    Global { d: Reg, g: u32 },
    SetGlobal { g: u32, s: Reg },
    GlobalArray { d: Reg, g: u32, i: Reg },
    SetGlobalArray { g: u32, i: Reg, s: Reg },
    LocalArray { d: Reg, a: u16, i: Reg },
    SetLocalArray { a: u16, i: Reg, s: Reg },
    Unary { op: Un, d: Reg, s: Reg },
    Binary { op: Bin, d: Reg, a: Reg, b: Reg },
    Jump { to: u32 },
    /// To `to` if `c` is true.
    JumpIf { c: Reg, to: u32 },
    JumpIfNot { c: Reg, to: u32 },
    /// Function `f` called with its arguments in `args`, `args + 1` ...,
    /// its value into `d` (or [`NONE`]).
    Call { f: u32, args: Reg, d: Reg },
    Native { n: u32, args: Reg, d: Reg },
    /// The method in slot `slot` of the table of the class of the object
    /// in `args` (its own, its parent's ...: a `stub`'s, an interface's),
    /// called with the object and its arguments after it.
    CallMethod { slot: u16, args: Reg, d: Reg },
    Return,
    ReturnValue { s: Reg },
    /// An object of the class made: its fields zeros, a number of its
    /// family given.
    New { d: Reg, class: u32 },
    Field { d: Reg, o: Reg, i: u16 },
    SetField { o: Reg, i: u16, s: Reg },
    /// An element `i` of the field array `a`.
    FieldArray { d: Reg, o: Reg, a: u16, i: Reg },
    SetFieldArray { o: Reg, a: u16, i: Reg, s: Reg },
    /// The object's number (0 for null).
    Number { d: Reg, o: Reg },
    /// The object of the family with number `i` (null if none).
    At { d: Reg, family: u32, i: Reg },
    /// The object's number given back to its family (destroyed).
    Release { o: Reg },
    /// The object's class's type number (vJASS's `getType()`).
    TypeId { d: Reg, o: Reg },
    /// `s` if it's an object of the class or of one of its children, else
    /// null.
    Cast { d: Reg, s: Reg, class: u32 },
    /// The `code` in `c` run as the game's `ExecuteFunc` runs a function
    /// (UjAPI's `ExecuteCode`): a thread of its own, by the host
    /// ([`Host::execute`]); null: nothing.
    Execute { c: Reg },
}

/// A class (vJASS's struct or interface).
#[derive(Debug, Clone)]
pub struct Class {
    pub name: String,
    pub parent: Option<u32>,
    /// Its family (the root of its parents): instances numbered in it.
    pub family: u32,
    /// What `getType()` gives (vJASS's `S.typeid`).
    pub type_id: i32,
    /// Every field's type, its parents' first.
    pub fields: Vec<Ty>,
    pub arrays: Vec<Ty>,
    /// Its methods' table: each slot's function (taking the object
    /// first), its parents' slots first.
    pub methods: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct Function {
    pub name: String,
    pub params: Vec<Ty>,
    pub returns: Ty,
    /// Every register's type: the parameters, the locals, the
    /// temporaries.
    pub regs: Vec<Ty>,
    /// How many registers are variables (the parameters and locals: a
    /// handle set in one is held).
    pub vars: u16,
    /// Local arrays' element types.
    pub arrays: Vec<Ty>,
    pub code: Vec<Op>,
    /// Each op's source line (1-based; 0 none).
    pub lines: Vec<u32>,
    /// The file its lines are of, as the build names it (empty: none).
    pub file: String,
    /// Its variables' names (the parameters', then the locals'; as many
    /// as `vars`, or none): a debugger's.
    pub names: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Native {
    pub name: String,
    pub params: Vec<Ty>,
    pub returns: Ty,
}

#[derive(Debug, Clone)]
pub struct Global {
    pub name: String,
    pub ty: Ty,
    pub array: bool,
    /// An array's elements as it was declared (`integer array a[20000]`),
    /// 0 without: it has [`Program::array_size`], or these when more.
    pub size: u32,
}

#[derive(Debug, Default)]
pub struct Program {
    pub functions: Vec<Function>,
    pub natives: Vec<Native>,
    pub globals: Vec<Global>,
    pub strings: Vec<Rc<[u8]>>,
    /// The literals of reals, as the game's lexer reads one (Game.dll
    /// 0x6F466690, `JassLex_Real`): the integer part's digits, the
    /// fraction's and 10 to the fraction's length, integers that wrap; the
    /// real is `int + fraction / power` in the machine's arithmetic
    /// ([`Reals`]: `0.49999997` is 0.5 to the game).
    pub reals: Vec<[i32; 3]>,
    /// The function setting the globals that have a value (in their
    /// order).
    pub init: u32,
    pub classes: Vec<Class>,
    /// How many families the classes make.
    pub families: u32,
    /// An array's elements (`[build] array_size=`); 0: the game's
    /// ([`ARRAY_SIZE`]).
    pub array_size: u32,
    /// The game's script for a map with this program and no `war3map.j`
    /// (`[build] script=jvm`): its declarations only (types, natives,
    /// globals, functions with no bodies), what the game's compiler is
    /// given where ours runs the map (wc3-run gives it as the map's
    /// `war3map.j`). Empty: the map has its `war3map.j`.
    pub script: Vec<u8>,
}

impl Program {
    pub fn function(&self, name: &str) -> Option<u32> {
        self.functions.iter().position(|f| f.name == name).map(|i| i as u32)
    }

    /// The elements of an array declared with `size` (0: without one): a
    /// place past them reads as zero and isn't set.
    pub fn places(&self, size: u32) -> u32 {
        size.max(if self.array_size == 0 { ARRAY_SIZE } else { self.array_size })
    }
}

/// The game's arithmetic of reals (bits in, bits out).
#[derive(Clone, Copy)]
pub struct Reals {
    pub add: fn(u32, u32) -> u32,
    pub sub: fn(u32, u32) -> u32,
    pub mul: fn(u32, u32) -> u32,
    pub div: fn(u32, u32) -> u32,
    pub from_int: fn(u32) -> u32,
}

/// IEEE single precision (tests; the game's are softfloat's).
pub const IEEE: Reals = Reals {
    add: |a, b| (f32::from_bits(a) + f32::from_bits(b)).to_bits(),
    sub: |a, b| (f32::from_bits(a) - f32::from_bits(b)).to_bits(),
    mul: |a, b| (f32::from_bits(a) * f32::from_bits(b)).to_bits(),
    div: |a, b| (f32::from_bits(a) / f32::from_bits(b)).to_bits(),
    from_int: |v| (v as i32 as f32).to_bits(),
};

/// The game's arrays: 8192 elements (JASS_MAX_ARRAY_SIZE; a program may
/// have more, [`Program::places`]), each read before it's set its type's
/// zero; past the end read as zero, set not.
pub const ARRAY_SIZE: u32 = 8192;

#[derive(Debug, Clone)]
pub struct Array {
    elems: Vec<Value>,
    ty: Ty,
}

impl Array {
    pub fn new(ty: Ty) -> Self {
        Array { elems: Vec::new(), ty }
    }

    pub fn get(&self, i: i32) -> Value {
        if i < 0 {
            return self.ty.zero();
        }
        self.elems.get(i as usize).cloned().unwrap_or_else(|| self.ty.zero())
    }

    /// Its element set, if it's one of its `places`: the value it held.
    fn set(&mut self, i: i32, v: Value, places: u32) -> Option<Value> {
        let i = usize::try_from(i).ok().filter(|&i| i < places as usize)?;
        if self.elems.len() <= i {
            self.elems.resize(i + 1, self.ty.zero());
        }
        Some(std::mem::replace(&mut self.elems[i], v))
    }
}

/// Why a native stops the thread after it returns.
#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    /// It waits (TriggerSleepAction ...): the thread goes on later, the
    /// native's value had.
    Sleep(Value),
    /// The thread ends.
    Abort,
}

/// A hash of where a thread is: its functions and their ops, the first call
/// to the last (the same in every game of one script).
fn place(calls: impl Iterator<Item = (u32, u32)>) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for b in calls.flat_map(|(f, pc)| [f, pc]).flat_map(u32::to_le_bytes) {
        h = (h ^ b as u32).wrapping_mul(0x0100_0193);
    }
    h
}

/// The game, as the VM sees it.
pub trait Host {
    /// Native `n` of the program called with `args` (each of its
    /// parameter's type); its value of its type (`Unset` for nothing).
    fn native(&mut self, vm: &Vm, n: u32, args: Vec<Value>) -> Result<Value, Stop>;
    /// Whether native `n` is to be told where in the script it's called
    /// ([`Host::called_at`]).
    fn asks_place(&self, _vm: &Vm, _n: u32) -> bool {
        false
    }
    /// The place the native called next is called at (a hash of its thread's calls: the same in every game of one script).
    fn called_at(&mut self, _place: u32) {}
    /// Function `f` (taking nothing) run as `ExecuteFunc` runs it: a
    /// thread of its own, with its caller's event responses, run till it
    /// ends or waits (then the caller goes on; it goes on later, as any
    /// thread waiting). `Err(Abort)` ends the caller.
    fn execute(&mut self, vm: &Vm, f: u32) -> Result<(), Stop>;
    /// A handle held (`true`) or let go by a variable.
    fn handle(&mut self, id: u32, hold: bool);
    /// A global that isn't an array changed (the game tells it on, for
    /// TriggerRegisterVariableEvent).
    fn global_changed(&mut self, _vm: &Vm, _g: u32, _v: &Value) {}
    /// With [`Vm::debug`] on: `t` about to run a statement (an op whose
    /// line isn't the last one's of its frame, or a jump back): a
    /// debugger's breakpoints and steps. It may wait (the thread with it).
    fn line(&mut self, _vm: &Vm, _t: &Thread) {}
}

/// Why a thread ended without its function's value.
#[derive(Debug, Clone, PartialEq)]
pub enum Fault {
    /// Code 6: a variable read before it was set.
    Unset { function: String, line: u32 },
    /// Code 7: divided by zero.
    DivisionByZero { function: String, line: u32 },
    /// A method of a null object dispatched by its class (code 6 to the
    /// game); its fields are instance 0's.
    Null { function: String, line: u32 },
    /// A value not of its register's kind: a program run unverified, or
    /// a host's native giving another type than it says.
    Kind { function: String, line: u32 },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Its function returned (`Unset` for nothing): code 1.
    Done(Value),
    /// Waiting: code 3; [`Vm::run`] the thread again to go on.
    Slept,
    /// Its operations' limit reached: code 2.
    Limit,
    /// A native ended it: code 4.
    Aborted,
    Fault(Fault),
}

#[derive(Debug)]
struct Frame {
    function: u32,
    pc: u32,
    regs: Vec<Value>,
    arrays: Vec<Array>,
    /// The caller's register its value goes to ([`NONE`]: none).
    ret: Reg,
}

/// A thread: its calls.
#[derive(Debug, Default)]
pub struct Thread {
    frames: Vec<Frame>,
    /// The debugger's: where [`Host::line`] was last told (frames, the
    /// function, the op).
    told: Cell<(usize, u32, u32)>,
}

/// A frame of a thread, for a debugger: its function, the op it's at, its
/// line, its registers (its variables first).
#[derive(Debug)]
pub struct FrameView<'a> {
    pub function: u32,
    pub pc: u32,
    pub line: u32,
    pub regs: &'a [Value],
}

impl Thread {
    pub fn function(&self) -> Option<u32> {
        self.frames.first().map(|f| f.function)
    }

    /// The function it's in (the innermost frame's).
    pub fn running(&self) -> Option<u32> {
        self.frames.last().map(|f| f.function)
    }

    /// Its frames, the innermost first.
    pub fn frames<'a>(&'a self, program: &Program) -> Vec<FrameView<'a>> {
        let top = self.frames.len();
        self.frames
            .iter()
            .enumerate()
            .rev()
            .map(|(i, f)| {
                // The innermost at the op about to run; the callers at their call.
                let at = if i + 1 == top { f.pc } else { f.pc.saturating_sub(1) };
                let line = program.functions.get(f.function as usize).and_then(|func| func.lines.get(at as usize)).copied().unwrap_or(0);
                FrameView { function: f.function, pc: at, line, regs: &f.regs }
            })
            .collect()
    }

    /// How many frames it has.
    pub fn depth(&self) -> usize {
        self.frames.len()
    }
}

/// A program's run: its globals. Shared by its threads; borrowed only
/// between natives (a native may run the script again: a callback).
pub struct Vm {
    pub program: Rc<Program>,
    pub reals: Reals,
    /// The program's reals ([`Program::reals`]), worked out.
    literals: Vec<u32>,
    globals: RefCell<Vec<Value>>,
    arrays: RefCell<Vec<Array>>,
    /// Global index → its array's or value's index.
    slots: Vec<u32>,
    pub initialized: Cell<bool>,
    families: RefCell<Vec<Family>>,
    /// The game's leak kept (`true`): a function's return lets go of the
    /// handles its parameters hold, not its locals' (a local left set
    /// keeps its handle's id from being given again: the game's VM, a
    /// replay recorded on it). Off (the default): every variable's, the
    /// local arrays' too.
    pub leak_locals: Cell<bool>,
    /// A debugger's: [`Host::line`] told each statement.
    pub debug: Cell<bool>,
    /// Instance 0 of each class (by the class declaring the field): what
    /// a null object's fields are, as vJASS's `S(0).next` (its arrays'
    /// element 0, a list's head). Made when first used.
    zeros: RefCell<std::collections::HashMap<u32, Rc<Object>>>,
}

/// A family's objects by number (1 on; numbers given back given again,
/// the last first).
#[derive(Default)]
struct Family {
    objects: Vec<Option<Rc<Object>>>,
    free: Vec<u32>,
}

fn hold(host: &mut dyn Host, ty: Ty, old: &Value, new: &Value) {
    if ty != Ty::Handle {
        return;
    }
    let raw = |v: &Value| if let Value::Handle(h) = *v { h } else { 0 };
    let (o, n) = (raw(old), raw(new));
    if o != n {
        if o != 0 {
            host.handle(o, false);
        }
        if n != 0 {
            host.handle(n, true);
        }
    }
}

fn truth(v: &Value) -> bool {
    match *v {
        Value::Bool(b) => b,
        Value::Int(i) => i != 0,
        Value::Handle(h) => h != 0,
        _ => false,
    }
}

/// Why an operation can't go on (the thread ends with it).
enum Why {
    Unset,
    Zero,
    Null,
    Kind,
}

impl Vm {
    pub fn new(program: Rc<Program>, reals: Reals) -> Self {
        let (mut values, mut arrays, mut slots) = (Vec::new(), Vec::new(), Vec::new());
        for g in &program.globals {
            if g.array {
                slots.push(arrays.len() as u32);
                arrays.push(Array::new(g.ty));
            } else {
                slots.push(values.len() as u32);
                values.push(Value::Unset);
            }
        }
        let families = RefCell::new((0..program.families).map(|_| Family::default()).collect());
        let int = |v: i32| (reals.from_int)(v as u32);
        let literals = program.reals.iter().map(|&[i, f, p]| (reals.add)(int(i), (reals.div)(int(f), int(p)))).collect();
        Vm { program, reals, literals, globals: RefCell::new(values), arrays: RefCell::new(arrays), slots, initialized: Cell::new(false), families, leak_locals: Cell::new(false), debug: Cell::new(false), zeros: RefCell::default() }
    }

    /// A global's value (`Unset` before it's set).
    pub fn global(&self, g: u32) -> Value {
        self.globals.borrow()[self.slots[g as usize] as usize].clone()
    }

    pub fn global_element(&self, g: u32, i: i32) -> Value {
        self.arrays.borrow()[self.slots[g as usize] as usize].get(i)
    }

    /// How many elements of global array `g` were ever set past (the
    /// last set index + 1): those after it are its type's zero.
    pub fn global_len(&self, g: u32) -> usize {
        self.arrays.borrow()[self.slots[g as usize] as usize].elems.len()
    }

    /// A thread to call function `f` with `args` (its parameters' types),
    /// held as parameters are.
    pub fn thread(&self, f: u32, args: Vec<Value>, host: &mut dyn Host) -> Thread {
        let mut t = Thread::default();
        self.enter(&mut t, f, args, NONE, host);
        t
    }

    fn enter(&self, t: &mut Thread, f: u32, args: Vec<Value>, ret: Reg, host: &mut dyn Host) {
        let func = &self.program.functions[f as usize];
        let mut regs = args;
        for (v, &ty) in regs.iter().zip(&func.params) {
            hold(host, ty, &Value::Handle(0), v);
        }
        regs.resize(func.regs.len(), Value::Unset);
        let arrays = func.arrays.iter().map(|&ty| Array::new(ty)).collect();
        t.frames.push(Frame { function: f, pc: 0, regs, arrays, ret });
    }

    /// What a frame's variables hold let go (its function's returned, or
    /// its thread ended): the parameters', and unless the game's leak is
    /// kept the locals' and the local arrays' too.
    fn let_go(&self, frame: &Frame, host: &mut dyn Host) {
        let func = &self.program.functions[frame.function as usize];
        let n = if self.leak_locals.get() { func.params.len() } else { func.vars as usize };
        for (v, &ty) in frame.regs.iter().zip(&func.regs).take(n) {
            hold(host, ty, v, &Value::Handle(0));
        }
        if !self.leak_locals.get() {
            for a in &frame.arrays {
                for v in &a.elems {
                    hold(host, a.ty, v, &Value::Handle(0));
                }
            }
        }
    }

    /// A thread that won't go on (aborted, a fault, its operations'
    /// limit; one the game let go): what its frames' variables hold let
    /// go, the innermost first (none with the game's leak kept).
    pub fn end(&self, mut t: Thread, host: &mut dyn Host) {
        // (The game's VM lets go of nothing then.)
        if self.leak_locals.get() {
            return;
        }
        while let Some(frame) = t.frames.pop() {
            self.let_go(&frame, host);
        }
    }

    /// A new object of `class`, numbered in its family.
    /// Instance 0 (a null object, of type `class`) whose field `i` (array
    /// `i` with `array`) is read or set: the zero object of the class that
    /// declares it, so a parent's field is the same for its children's.
    fn zero(&self, class: u32, i: u16, array: bool) -> Rc<Object> {
        let program = &*self.program;
        let mut c = class;
        while let Some(p) = program.classes[c as usize].parent {
            let parent = &program.classes[p as usize];
            if (i as usize) < if array { parent.arrays.len() } else { parent.fields.len() } {
                c = p;
            } else {
                break;
            }
        }
        self.zeros.borrow_mut().entry(c).or_insert_with(|| Rc::new(Object::new(program, c, 0))).clone()
    }

    fn new_object(&self, class: u32) -> Rc<Object> {
        let program = &*self.program;
        let o = Rc::new(Object::new(program, class, 0));
        let mut families = self.families.borrow_mut();
        let f = &mut families[program.classes[class as usize].family as usize];
        let n = match f.free.pop() {
            Some(n) => n,
            None => {
                f.objects.push(None);
                f.objects.len() as u32
            }
        };
        f.objects[n as usize - 1] = Some(o.clone());
        o.number.set(n);
        o
    }

    /// Runs `t` until it ends or waits, at most `limit` operations.
    pub fn run(&self, t: &mut Thread, host: &mut dyn Host, limit: u32) -> Outcome {
        let mut count = 0u32;
        loop {
            if count >= limit {
                return Outcome::Limit;
            }
            count += 1;
            if self.debug.get() {
                self.tell(t, host);
            }
            match self.step(t, host) {
                Ok(None) => {}
                Ok(Some(o)) => return o,
                Err(why) => {
                    let (function, line) = match t.frames.last() {
                        Some(f) => {
                            let func = &self.program.functions[f.function as usize];
                            (func.name.clone(), func.lines.get(f.pc.saturating_sub(1) as usize).copied().unwrap_or(0))
                        }
                        None => (String::new(), 0),
                    };
                    return Outcome::Fault(match why {
                        Why::Unset => Fault::Unset { function, line },
                        Why::Zero => Fault::DivisionByZero { function, line },
                        Why::Null => Fault::Null { function, line },
                        Why::Kind => Fault::Kind { function, line },
                    });
                }
            }
        }
    }

    /// [`Host::line`] where `t` starts a statement.
    fn tell(&self, t: &mut Thread, host: &mut dyn Host) {
        let Some(f) = t.frames.last() else { return };
        let Some(func) = self.program.functions.get(f.function as usize) else { return };
        let line = func.lines.get(f.pc as usize).copied().unwrap_or(0);
        let (depth, function, pc) = t.told.get();
        let last = if depth == t.frames.len() && function == f.function { func.lines.get(pc as usize).copied() } else { None };
        t.told.set((t.frames.len(), f.function, f.pc));
        if line == 0 || (last == Some(line) && f.pc > pc) {
            return;
        }
        host.line(self, t);
    }

    /// One operation of `t`: how the run ends, if it does.
    fn step(&self, t: &mut Thread, host: &mut dyn Host) -> Result<Option<Outcome>, Why> {
        let program = &*self.program;
        let Some((frame, callers)) = t.frames.split_last_mut() else { return Ok(Some(Outcome::Done(Value::Unset))) };
        let func = &program.functions[frame.function as usize];
        let pc = frame.pc as usize;
        let Some(&op) = func.code.get(pc) else { return Err(Why::Kind) };
        frame.pc += 1;
        let Frame { regs, arrays, pc: frame_pc, .. } = frame;
        // A register read: set, or the thread ends (code 6).
        macro_rules! get {
            ($r:expr) => {
                match regs.get($r as usize) {
                    Some(Value::Unset) => return Err(Why::Unset),
                    Some(v) => v.clone(),
                    None => return Err(Why::Kind),
                }
            };
        }
        macro_rules! int {
            ($r:expr) => {
                match regs.get($r as usize) {
                    Some(Value::Int(i)) => *i,
                    Some(Value::Unset) => return Err(Why::Unset),
                    _ => return Err(Why::Kind),
                }
            };
        }
        macro_rules! real {
            ($r:expr) => {
                match regs.get($r as usize) {
                    Some(Value::Real(r)) => *r,
                    Some(Value::Unset) => return Err(Why::Unset),
                    _ => return Err(Why::Kind),
                }
            };
        }
        macro_rules! object {
            ($r:expr) => {
                match regs.get($r as usize) {
                    Some(Value::Object(Some(o))) => o.clone(),
                    Some(Value::Object(None)) => return Err(Why::Null),
                    Some(Value::Unset) => return Err(Why::Unset),
                    _ => return Err(Why::Kind),
                }
            };
        }
        // The object whose field `i` (array `i`) is used: a null one's
        // instance 0 of its register's class.
        macro_rules! member_of {
            ($r:expr, $i:expr, $array:expr) => {
                match regs.get($r as usize) {
                    Some(Value::Object(Some(o))) => o.clone(),
                    Some(Value::Object(None)) => match func.regs.get($r as usize) {
                        Some(Ty::Object(c)) => self.zero(*c, $i, $array),
                        _ => return Err(Why::Kind),
                    },
                    Some(Value::Unset) => return Err(Why::Unset),
                    _ => return Err(Why::Kind),
                }
            };
        }
        // A register written: a variable's handle held (the old one let
        // go); no register ([`NONE`]): nothing.
        macro_rules! put {
            ($d:expr, $v:expr) => {{
                let (d, v) = ($d as usize, $v);
                if d != NONE as usize {
                    let ty = *func.regs.get(d).ok_or(Why::Kind)?;
                    if !ty.holds(&v) {
                        return Err(Why::Kind);
                    }
                    let old = std::mem::replace(regs.get_mut(d).ok_or(Why::Kind)?, v);
                    if d < func.vars as usize {
                        hold(host, ty, &old, &regs[d]);
                    }
                }
            }};
        }
        // The arguments of a call: `n` registers from `args`.
        macro_rules! args {
            ($args:expr, $n:expr) => {{
                let (a, n) = ($args as usize, $n);
                let mut out = Vec::with_capacity(n);
                for k in a..a + n {
                    out.push(get!(k));
                }
                out
            }};
        }
        match op {
            Op::Int { d, v } => put!(d, Value::Int(v)),
            Op::Real { d, r } => put!(d, Value::Real(*self.literals.get(r as usize).ok_or(Why::Kind)?)),
            Op::Bool { d, v } => put!(d, Value::Bool(v)),
            Op::Str { d, s } => put!(d, Value::Str(Some(program.strings.get(s as usize).ok_or(Why::Kind)?.clone()))),
            Op::Null { d } => put!(d, func.regs.get(d as usize).ok_or(Why::Kind)?.zero()),
            Op::Code { d, f } => put!(d, Value::Code(Some(f))),
            Op::Move { d, s } => put!(d, get!(s)),
            Op::Global { d, g } => {
                let v = self.global(g);
                if v == Value::Unset {
                    return Err(Why::Unset);
                }
                put!(d, v);
            }
            Op::SetGlobal { g, s } => {
                let v = get!(s);
                let old = std::mem::replace(&mut self.globals.borrow_mut()[self.slots[g as usize] as usize], v.clone());
                hold(host, program.globals[g as usize].ty, &old, &v);
                if old != v {
                    host.global_changed(self, g, &v);
                }
            }
            Op::GlobalArray { d, g, i } => {
                let i = int!(i);
                put!(d, self.global_element(g, i));
            }
            Op::SetGlobalArray { g, i, s } => {
                let (i, v) = (int!(i), get!(s));
                let old = self.arrays.borrow_mut()[self.slots[g as usize] as usize].set(i, v.clone(), self.program.places(self.program.globals[g as usize].size));
                if let Some(old) = old {
                    hold(host, program.globals[g as usize].ty, &old, &v);
                }
            }
            Op::LocalArray { d, a, i } => {
                let i = int!(i);
                let v = arrays.get(a as usize).ok_or(Why::Kind)?.get(i);
                put!(d, v);
            }
            Op::SetLocalArray { a, i, s } => {
                let (i, v) = (int!(i), get!(s));
                let array = arrays.get_mut(a as usize).ok_or(Why::Kind)?;
                let ty = array.ty;
                if let Some(old) = array.set(i, v.clone(), self.program.places(0)) {
                    hold(host, ty, &old, &v);
                }
            }
            Op::Unary { op, d, s } => {
                let v = match op {
                    Un::I2R => Value::Real((self.reals.from_int)(int!(s) as u32)),
                    Un::NegI => Value::Int(int!(s).wrapping_neg()),
                    Un::NegR => Value::Real(real!(s) ^ 0x8000_0000),
                    Un::Not => Value::Bool(!truth(&get!(s))),
                };
                put!(d, v);
            }
            Op::Binary { op, d, a, b } => {
                let v = match op {
                    Bin::AddI | Bin::SubI | Bin::MulI | Bin::DivI | Bin::ModI => {
                        let (x, y) = (int!(a), int!(b));
                        Value::Int(match op {
                            Bin::AddI => x.wrapping_add(y),
                            Bin::SubI => x.wrapping_sub(y),
                            Bin::MulI => x.wrapping_mul(y),
                            Bin::DivI if y == 0 => return Err(Why::Zero),
                            // i32::MIN / -1: the game's idiv faults (the
                            // process ends); here it wraps.
                            Bin::DivI => x.wrapping_div(y),
                            _ if y == 0 => 0,
                            _ => x.wrapping_rem(y),
                        })
                    }
                    Bin::AddR | Bin::SubR | Bin::MulR | Bin::DivR => {
                        let (x, y) = (real!(a), real!(b));
                        Value::Real(match op {
                            Bin::AddR => (self.reals.add)(x, y),
                            Bin::SubR => (self.reals.sub)(x, y),
                            Bin::MulR => (self.reals.mul)(x, y),
                            _ if y & 0x7FFF_FFFF == 0 => return Err(Why::Zero),
                            _ => (self.reals.div)(x, y),
                        })
                    }
                    Bin::Concat => {
                        let bytes = |v: Value| match v {
                            Value::Str(Some(s)) => s.to_vec(),
                            _ => Vec::new(),
                        };
                        let mut r = bytes(get!(a));
                        r.extend(bytes(get!(b)));
                        Value::Str(Some(r.into()))
                    }
                    Bin::Eq(c) | Bin::Ne(c) => {
                        let (x, y) = (get!(a), get!(b));
                        let eq = matches!(op, Bin::Eq(_));
                        let r = match (c, &x, &y) {
                            // ==: a difference under 0.001; !=: the bits.
                            (Cmp::Real, Value::Real(p), Value::Real(q)) if eq => {
                                let diff = (self.reals.sub)(*p, *q) & 0x7FFF_FFFF;
                                f32::from_bits(diff) < f32::from_bits(0x3A83_126F)
                            }
                            (Cmp::Bool, _, _) => truth(&x) == truth(&y),
                            _ => x == y,
                        };
                        Value::Bool(r == eq)
                    }
                    Bin::LtI | Bin::LeI | Bin::GtI | Bin::GeI => {
                        let (x, y) = (int!(a), int!(b));
                        Value::Bool(match op {
                            Bin::LtI => x < y,
                            Bin::LeI => x <= y,
                            Bin::GtI => x > y,
                            _ => x >= y,
                        })
                    }
                    Bin::LtR | Bin::LeR | Bin::GtR | Bin::GeR => {
                        let (x, y) = (f32::from_bits(real!(a)), f32::from_bits(real!(b)));
                        Value::Bool(match op {
                            Bin::LtR => x < y,
                            Bin::LeR => x <= y,
                            Bin::GtR => x > y,
                            _ => x >= y,
                        })
                    }
                };
                put!(d, v);
            }
            Op::Jump { to } => *frame_pc = to,
            Op::JumpIf { c, to } => {
                if truth(&get!(c)) {
                    *frame_pc = to;
                }
            }
            Op::JumpIfNot { c, to } => {
                if !truth(&get!(c)) {
                    *frame_pc = to;
                }
            }
            Op::Call { f, args, d } => {
                let n = program.functions.get(f as usize).ok_or(Why::Kind)?.params.len();
                let a = args!(args, n);
                self.enter(t, f, a, d, host);
            }
            Op::CallMethod { slot, args, d } => {
                let o = object!(args);
                let f = *program.classes[o.class as usize].methods.get(slot as usize).ok_or(Why::Kind)?;
                let n = program.functions.get(f as usize).ok_or(Why::Kind)?.params.len();
                let a = args!(args, n);
                self.enter(t, f, a, d, host);
            }
            Op::Native { n, args, d } => {
                let native = program.natives.get(n as usize).ok_or(Why::Kind)?;
                let a = args!(args, native.params.len());
                let returns = native.returns;
                if host.asks_place(self, n) {
                    host.called_at(place(callers.iter().map(|f| (f.function, f.pc)).chain([(frame.function, *frame_pc)])));
                }
                let (v, out) = match host.native(self, n, a) {
                    Ok(v) => (v, None),
                    Err(Stop::Sleep(v)) => (v, Some(Outcome::Slept)),
                    Err(Stop::Abort) => return Ok(Some(Outcome::Aborted)),
                };
                if returns != Ty::Nothing {
                    put!(d, v);
                }
                return Ok(out);
            }
            Op::Execute { c } => {
                if let Value::Code(Some(f)) = get!(c)
                    && let Err(Stop::Abort) = host.execute(self, f)
                {
                    return Ok(Some(Outcome::Aborted));
                }
            }
            Op::New { d, class } => put!(d, Value::Object(Some(self.new_object(class)))),
            Op::Field { d, o, i } => {
                let o = member_of!(o, i, false);
                let v = o.fields.borrow().get(i as usize).cloned().ok_or(Why::Kind)?;
                put!(d, v);
            }
            Op::SetField { o, i, s } => {
                let (o, v) = (member_of!(o, i, false), get!(s));
                let ty = *program.classes[o.class as usize].fields.get(i as usize).ok_or(Why::Kind)?;
                let old = std::mem::replace(o.fields.borrow_mut().get_mut(i as usize).ok_or(Why::Kind)?, v.clone());
                hold(host, ty, &old, &v);
            }
            Op::FieldArray { d, o, a, i } => {
                let (o, i) = (member_of!(o, a, true), int!(i));
                let v = o.arrays.borrow().get(a as usize).ok_or(Why::Kind)?.get(i);
                put!(d, v);
            }
            Op::SetFieldArray { o, a, i, s } => {
                let (o, i, v) = (member_of!(o, a, true), int!(i), get!(s));
                let mut arrays = o.arrays.borrow_mut();
                let array = arrays.get_mut(a as usize).ok_or(Why::Kind)?;
                let ty = array.ty;
                if let Some(old) = array.set(i, v.clone(), self.program.places(0)) {
                    hold(host, ty, &old, &v);
                }
            }
            Op::Number { d, o } => {
                let n = match get!(o) {
                    Value::Object(Some(o)) => o.number.get(),
                    _ => 0,
                };
                put!(d, Value::Int(n as i32));
            }
            Op::At { d, family, i } => {
                let n = int!(i);
                let families = self.families.borrow();
                let f = families.get(family as usize).ok_or(Why::Kind)?;
                let o = if n > 0 { f.objects.get(n as usize - 1).cloned().flatten() } else { None };
                drop(families);
                put!(d, Value::Object(o));
            }
            Op::Release { o } => {
                let o = object!(o);
                let n = o.number.replace(0);
                if n > 0 {
                    let mut families = self.families.borrow_mut();
                    let f = &mut families[program.classes[o.class as usize].family as usize];
                    if let Some(x) = f.objects.get_mut(n as usize - 1) {
                        *x = None;
                        f.free.push(n);
                    }
                }
            }
            Op::TypeId { d, o } => {
                let o = object!(o);
                put!(d, Value::Int(program.classes[o.class as usize].type_id));
            }
            Op::Cast { d, s, class } => {
                let v = match get!(s) {
                    Value::Object(Some(o)) => {
                        let mut k = Some(o.class);
                        while let Some(x) = k.filter(|&x| x != class) {
                            k = program.classes[x as usize].parent;
                        }
                        k.map(|_| o)
                    }
                    _ => None,
                };
                put!(d, Value::Object(v));
            }
            Op::Return | Op::ReturnValue { .. } => {
                let v = if let Op::ReturnValue { s } = op { get!(s) } else { Value::Unset };
                let frame = t.frames.pop().ok_or(Why::Kind)?;
                self.let_go(&frame, host);
                let Some(caller) = t.frames.last_mut() else { return Ok(Some(Outcome::Done(v))) };
                if func.returns != Ty::Nothing && frame.ret != NONE {
                    let cf = &program.functions[caller.function as usize];
                    let d = frame.ret as usize;
                    let ty = *cf.regs.get(d).ok_or(Why::Kind)?;
                    if !ty.holds(&v) {
                        return Err(Why::Kind);
                    }
                    let old = std::mem::replace(caller.regs.get_mut(d).ok_or(Why::Kind)?, v);
                    if d < cf.vars as usize {
                        hold(host, ty, &old, &caller.regs[d]);
                    }
                }
            }
        }
        Ok(None)
    }
}

/// A run's state as bytes (a saved game), read back by a VM of the same
/// program: values, arrays, objects, threads, globals. Handles are kept
/// as their ids (the game's save keeps its handles, and what they're held
/// by). Objects go in a table, each once: its class and number, then the
/// rest (which refers to objects by their place in it), then each
/// object's fields, so one held in several places, or in itself, comes
/// back so. What's read is checked as a program is: each value of its
/// place's type, each place in the program (a save is a file from
/// outside too).
pub mod saved {
    use super::*;
    use std::collections::HashMap;

    pub fn u32(w: &mut Vec<u8>, v: u32) {
        w.extend(v.to_le_bytes());
    }

    pub fn bytes(w: &mut Vec<u8>, b: &[u8]) {
        u32(w, b.len() as u32);
        w.extend(b);
    }

    /// What's read: a part of the bytes, gone through.
    pub struct Reader<'a>(pub &'a [u8]);

    impl<'a> Reader<'a> {
        pub fn u32(&mut self) -> Result<u32, String> {
            let (h, t) = self.0.split_at_checked(4).ok_or("the saved state ends early")?;
            self.0 = t;
            Ok(u32::from_le_bytes(h.try_into().unwrap()))
        }

        pub fn bytes(&mut self) -> Result<&'a [u8], String> {
            let n = self.u32()? as usize;
            let (h, t) = self.0.split_at_checked(n).ok_or("the saved state ends early")?;
            self.0 = t;
            Ok(h)
        }
    }

    /// Objects found as values are written, each given its place.
    #[derive(Default)]
    struct Writer {
        places: HashMap<*const Object, u32>,
        objects: Vec<Rc<Object>>,
    }

    impl Writer {
        fn value(&mut self, w: &mut Vec<u8>, v: &Value) {
            match v {
                Value::Unset => u32(w, 0),
                Value::Int(i) => [1, *i as u32].iter().for_each(|&x| u32(w, x)),
                Value::Real(r) => [2, *r].iter().for_each(|&x| u32(w, x)),
                Value::Bool(b) => [3, *b as u32].iter().for_each(|&x| u32(w, x)),
                Value::Str(None) => u32(w, 4),
                Value::Str(Some(s)) => {
                    u32(w, 5);
                    bytes(w, s);
                }
                Value::Handle(h) => [6, *h].iter().for_each(|&x| u32(w, x)),
                Value::Code(None) => u32(w, 7),
                Value::Code(Some(f)) => [8, *f].iter().for_each(|&x| u32(w, x)),
                Value::Object(None) => u32(w, 9),
                Value::Object(Some(o)) => {
                    let place = self.object(o);
                    [10, place].iter().for_each(|&x| u32(w, x));
                }
            }
        }

        fn object(&mut self, o: &Rc<Object>) -> u32 {
            let next = self.objects.len() as u32;
            *self.places.entry(Rc::as_ptr(o)).or_insert_with(|| {
                self.objects.push(o.clone());
                next
            })
        }

        fn values(&mut self, w: &mut Vec<u8>, vs: &[Value]) {
            u32(w, vs.len() as u32);
            vs.iter().for_each(|v| self.value(w, v));
        }

        fn thread(&mut self, w: &mut Vec<u8>, t: &Thread) {
            u32(w, t.frames.len() as u32);
            for f in &t.frames {
                u32(w, f.function);
                u32(w, f.pc);
                u32(w, f.ret as u32);
                self.values(w, &f.regs);
                u32(w, f.arrays.len() as u32);
                f.arrays.iter().for_each(|a| self.values(w, &a.elems));
            }
        }
    }

    struct Loader<'p> {
        program: &'p Program,
        objects: Vec<Rc<Object>>,
    }

    impl Loader<'_> {
        fn value(&self, r: &mut Reader) -> Result<Value, String> {
            Ok(match r.u32()? {
                0 => Value::Unset,
                1 => Value::Int(r.u32()? as i32),
                2 => Value::Real(r.u32()?),
                3 => Value::Bool(r.u32()? != 0),
                4 => Value::Str(None),
                5 => Value::Str(Some(r.bytes()?.into())),
                6 => Value::Handle(r.u32()?),
                7 => Value::Code(None),
                8 => {
                    let f = r.u32()?;
                    if f as usize >= self.program.functions.len() {
                        return Err("a code of a function the program hasn't".into());
                    }
                    Value::Code(Some(f))
                }
                9 => Value::Object(None),
                10 => Value::Object(Some(self.objects.get(r.u32()? as usize).ok_or("an object the save hasn't")?.clone())),
                t => return Err(format!("a value of kind {t}")),
            })
        }

        /// A value where one of `ty` goes (an object one of its class).
        fn typed(&self, r: &mut Reader, ty: Ty) -> Result<Value, String> {
            let v = self.value(r)?;
            let fits = match (&v, ty) {
                (Value::Object(Some(o)), Ty::Object(c)) => is_a(self.program, o.class, c),
                _ => ty.holds(&v),
            };
            if fits { Ok(v) } else { Err(format!("a value {v:?} where a {ty:?} goes")) }
        }

        fn values(&self, r: &mut Reader, ty: impl Fn(usize) -> Option<Ty>) -> Result<Vec<Value>, String> {
            (0..r.u32()? as usize).map(|i| self.typed(r, ty(i).ok_or("more values saved than places for them")?)).collect()
        }

        fn thread(&self, r: &mut Reader) -> Result<Thread, String> {
            let program = self.program;
            let mut frames = Vec::new();
            let n = r.u32()?;
            for k in 0..n {
                let function = r.u32()?;
                let func = program.functions.get(function as usize).ok_or("a function the program hasn't")?;
                let pc = r.u32()?;
                if pc as usize >= func.code.len() {
                    return Err(format!("{} has no operation {pc}", func.name));
                }
                let ret = r.u32()?;
                // Where its value goes: a register of its caller's.
                let fits = ret == NONE as u32 || (k > 0 && frames.last().is_some_and(|c: &Frame| (ret as usize) < program.functions[c.function as usize].regs.len()));
                if !fits {
                    return Err(format!("{}'s value saved going where its caller has no register", func.name));
                }
                let regs = self.values(r, |i| func.regs.get(i).copied())?;
                let n = r.u32()? as usize;
                if n != func.arrays.len() || regs.len() != func.regs.len() {
                    return Err(format!("{}'s registers aren't those saved", func.name));
                }
                let arrays = func.arrays.iter().map(|&ty| Ok(Array { elems: self.values(r, |_| Some(ty))?, ty })).collect::<Result<_, String>>()?;
                frames.push(Frame { function, pc, regs, arrays, ret: ret as Reg });
            }
            Ok(Thread { frames, ..Default::default() })
        }
    }

    /// Whether class `c` is `p` or one of its children.
    pub(crate) fn is_a(program: &Program, mut c: u32, p: u32) -> bool {
        for _ in 0..=program.classes.len() {
            if c == p {
                return true;
            }
            match program.classes.get(c as usize).and_then(|x| x.parent) {
                Some(x) => c = x,
                None => return false,
            }
        }
        false
    }

    impl Vm {
        /// Its globals (set or not), arrays, objects, and `threads`.
        pub fn save(&self, threads: &[&Thread], out: &mut Vec<u8>) {
            let mut x = Writer::default();
            let mut w = Vec::new();
            u32(&mut w, self.initialized.get() as u32);
            x.values(&mut w, &self.globals.borrow());
            let arrays = self.arrays.borrow();
            u32(&mut w, arrays.len() as u32);
            arrays.iter().for_each(|a| x.values(&mut w, &a.elems));
            let families = self.families.borrow();
            u32(&mut w, families.len() as u32);
            for f in families.iter() {
                let objects: Vec<Value> = f.objects.iter().map(|o| Value::Object(o.clone())).collect();
                x.values(&mut w, &objects);
                u32(&mut w, f.free.len() as u32);
                f.free.iter().for_each(|&n| u32(&mut w, n));
            }
            u32(&mut w, threads.len() as u32);
            threads.iter().for_each(|t| x.thread(&mut w, t));
            // The objects' fields (finding more objects, written after).
            let mut fields = Vec::new();
            let mut i = 0;
            while i < x.objects.len() {
                let o = x.objects[i].clone();
                x.values(&mut fields, &o.fields.borrow());
                let arrays = o.arrays.borrow();
                u32(&mut fields, arrays.len() as u32);
                arrays.iter().for_each(|a| x.values(&mut fields, &a.elems));
                i += 1;
            }
            u32(out, x.objects.len() as u32);
            for o in &x.objects {
                u32(out, o.class);
                u32(out, o.number.get());
            }
            out.extend(w);
            out.extend(fields);
        }

        /// What [`Vm::save`] wrote: the threads saved.
        pub fn load(&self, r: &mut Reader) -> Result<Vec<Thread>, String> {
            let program = &*self.program;
            let mut l = Loader { program, objects: Vec::new() };
            for _ in 0..r.u32()? {
                let c = r.u32()?;
                if c as usize >= program.classes.len() {
                    return Err("an object of a class the program hasn't".into());
                }
                l.objects.push(Rc::new(Object::new(program, c, r.u32()?)));
            }
            self.initialized.set(r.u32()? != 0);
            let scalars: Vec<Ty> = program.globals.iter().filter(|g| !g.array).map(|g| g.ty).collect();
            let globals = l.values(r, |i| scalars.get(i).copied())?;
            if globals.len() != scalars.len() {
                return Err("the globals aren't those saved".into());
            }
            let n = r.u32()? as usize;
            let mut arrays = Vec::new();
            {
                let have = self.arrays.borrow();
                if n != have.len() {
                    return Err("the global arrays aren't those saved".into());
                }
                for a in have.iter() {
                    arrays.push(Array { elems: l.values(r, |_| Some(a.ty))?, ty: a.ty });
                }
            }
            let n = r.u32()? as usize;
            if n != program.families as usize {
                return Err("the families aren't those saved".into());
            }
            let mut families = Vec::new();
            for f in 0..n {
                let mut objects = Vec::new();
                for _ in 0..r.u32()? {
                    match l.value(r)? {
                        Value::Object(o) if o.as_ref().is_none_or(|o| program.classes[o.class as usize].family as usize == f) => objects.push(o),
                        _ => return Err("a family's member that isn't one of its objects".into()),
                    }
                }
                let free = (0..r.u32()?).map(|_| r.u32()).collect::<Result<Vec<_>, _>>()?;
                if free.iter().any(|&k| k == 0 || k as usize > objects.len()) {
                    return Err("a family's number given back that it hasn't".into());
                }
                families.push(Family { objects, free });
            }
            // Each numbered object is its family's of that number, each
            // family's its own number's.
            for (f, family) in families.iter().enumerate() {
                for (k, o) in family.objects.iter().enumerate() {
                    if o.as_ref().is_some_and(|o| o.number.get() as usize != k + 1) || (o.is_some() && family.free.contains(&(k as u32 + 1))) {
                        return Err(format!("family {f}'s objects aren't numbered as saved"));
                    }
                }
            }
            for o in &l.objects {
                let n = o.number.get() as usize;
                let family = &families[program.classes[o.class as usize].family as usize];
                if n > 0 && !family.objects.get(n - 1).is_some_and(|x| x.as_ref().is_some_and(|x| Rc::ptr_eq(x, o))) {
                    return Err("an object numbered as its family hasn't".into());
                }
            }
            let threads = (0..r.u32()?).map(|_| l.thread(r)).collect::<Result<Vec<_>, _>>()?;
            for o in &l.objects {
                let class = &program.classes[o.class as usize];
                let fields = l.values(r, |i| class.fields.get(i).copied())?;
                if fields.len() != class.fields.len() {
                    return Err(format!("{}'s fields aren't those saved", class.name));
                }
                *o.fields.borrow_mut() = fields;
                let n = r.u32()? as usize;
                if n != class.arrays.len() {
                    return Err(format!("{}'s arrays aren't those saved", class.name));
                }
                for (a, &ty) in o.arrays.borrow_mut().iter_mut().zip(&class.arrays) {
                    a.elems = l.values(r, |_| Some(ty))?;
                }
            }
            // All read: the VM's state taken.
            *self.globals.borrow_mut() = globals;
            *self.arrays.borrow_mut() = arrays;
            *self.families.borrow_mut() = families;
            Ok(threads)
        }
    }
}
