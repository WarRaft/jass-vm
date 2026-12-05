//! The VM: a program's bytecode run with explicit frames, so a thread
//! that waits (a native's sleep) is kept as it is and goes on later. The
//! game is reached through [`Host`]; nothing here knows Game.dll.
//!
//! What it does is the game's interpreter's (Game.dll 1.26a, `Interpret`
//! at 0x6F45E9D0, its handlers read one by one): integers wrap; reals are
//! the game's softfloat ([`Reals`]); `==` of reals is a difference under
//! 0.001, `!=` their bits; an integer or real divided by zero ends the
//! thread (code 7); a variable read before it's set ends it (code 6);
//! `not` is "not above zero"; handles held by variables, arrays and
//! parameters are counted (set: the old one let go, the new one held, if
//! they differ), and when a function returns only its parameters let go
//! (the game's leak of locals, kept).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// A string's bytes (the game's are bytes, not UTF-8 text); `None` the
/// null string.
pub type Str = Option<Rc<[u8]>>;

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

impl Value {
    /// The value the game keeps (a register's, a variable's) where a
    /// change is decided: the same of two means nothing changed.
    fn raw(&self) -> Option<u32> {
        match *self {
            Value::Handle(h) => Some(h),
            _ => None,
        }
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
    /// An instance of a class.
    Object,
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
            Ty::Object => Value::Object(None),
            Ty::Nothing => Value::Unset,
        }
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Int(i32),
    Real(u32),
    Bool(bool),
    /// A string of the program's.
    Str(u32),
    Zero(Ty),
    Code(u32),
    Local(u16),
    SetLocal(u16),
    Global(u32),
    SetGlobal(u32),
    /// The index on the stack (the value after it for a set).
    LocalArray(u16),
    SetLocalArray(u16),
    GlobalArray(u32),
    SetGlobalArray(u32),
    I2R,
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
    NegI,
    NegR,
    Not,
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
    Jump(u32),
    JumpIfFalse(u32),
    JumpIfTrue(u32),
    /// `and`: false left on the stack and a jump, else it's dropped.
    AndJump(u32),
    /// `or`: true left on the stack and a jump, else it's dropped.
    OrJump(u32),
    Call(u32),
    Native(u32),
    Pop,
    Return,
    ReturnValue,
    /// An object of the class made: its fields zeros, a number of its
    /// family given.
    New(u32),
    /// A field of the object on the stack (the value after it for a set).
    Field(u16),
    SetField(u16),
    /// An element of a field array: the object, the index (the value).
    FieldArray(u16),
    SetFieldArray(u16),
    /// The method of the class's table (`slot`) of the object below the
    /// `args` arguments: the object's class's, its parent's ... (a
    /// `stub`'s, an interface's).
    CallMethod { slot: u16, args: u8 },
    /// The object's number (0 for null).
    Number,
    /// The object of the family with that number (null if none).
    At(u32),
    /// The object's number given back to its family (destroyed).
    Release,
    /// The object's class's type number (vJASS's `getType()`).
    TypeId,
    /// The object if it's of the class or one of its children, else null.
    Cast(u32),
    /// The `code` on the stack run as the game's `ExecuteFunc` runs a
    /// function (UjAPI's `ExecuteCode`): a thread of its own, by the host
    /// ([`Host::execute`]); null: nothing.
    Execute,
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
    /// Every local's type, the parameters first.
    pub locals: Vec<Ty>,
    /// Local arrays' element types.
    pub arrays: Vec<Ty>,
    pub code: Vec<Op>,
    /// Each op's source line (1-based; 0 none).
    pub lines: Vec<u32>,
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
}

#[derive(Debug, Default)]
pub struct Program {
    pub functions: Vec<Function>,
    pub natives: Vec<Native>,
    pub globals: Vec<Global>,
    pub strings: Vec<Rc<[u8]>>,
    /// The function setting the globals that have a value (in their
    /// order).
    pub init: u32,
    pub classes: Vec<Class>,
    /// How many families the classes make.
    pub families: u32,
}

impl Program {
    pub fn function(&self, name: &str) -> Option<u32> {
        self.functions.iter().position(|f| f.name == name).map(|i| i as u32)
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

/// The game's arrays: 8192 elements (JASS_MAX_ARRAY_SIZE), each read
/// before it's set its type's zero; past the end read as zero, set not.
pub const ARRAY_SIZE: i32 = 8192;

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

    /// The value it held, if it was set.
    fn set(&mut self, i: i32, v: Value) -> Option<Value> {
        if !(0..ARRAY_SIZE).contains(&i) {
            return None;
        }
        let i = i as usize;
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

/// The game, as the VM sees it.
pub trait Host {
    /// Native `n` of the program called with `args` (each of its
    /// parameter's type); its value of its type (`Unset` for nothing).
    fn native(&mut self, vm: &Vm, n: u32, args: Vec<Value>) -> Result<Value, Stop>;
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
}

/// Why a thread ended without its function's value.
#[derive(Debug, Clone, PartialEq)]
pub enum Fault {
    /// Code 6: a variable read before it was set.
    Unset { function: String, line: u32 },
    /// Code 7: divided by zero.
    DivisionByZero { function: String, line: u32 },
    /// A field or method of a null object (code 6 to the game).
    Null { function: String, line: u32 },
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
    locals: Vec<Value>,
    arrays: Vec<Array>,
}

/// A thread: its calls and what they compute.
#[derive(Debug, Default)]
pub struct Thread {
    frames: Vec<Frame>,
    stack: Vec<Value>,
}

impl Thread {
    pub fn function(&self) -> Option<u32> {
        self.frames.first().map(|f| f.function)
    }
}

/// A program's run: its globals. Shared by its threads; borrowed only
/// between natives (a native may run the script again: a callback).
pub struct Vm {
    pub program: Rc<Program>,
    pub reals: Reals,
    globals: RefCell<Vec<Value>>,
    arrays: RefCell<Vec<Array>>,
    /// Global index → its array's or value's index.
    slots: Vec<u32>,
    pub initialized: Cell<bool>,
    families: RefCell<Vec<Family>>,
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
    let (o, n) = (old.raw().unwrap_or(0), new.raw().unwrap_or(0));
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
        Vm { program, reals, globals: RefCell::new(values), arrays: RefCell::new(arrays), slots, initialized: Cell::new(false), families }
    }

    /// A global's value (`Unset` before it's set).
    pub fn global(&self, g: u32) -> Value {
        self.globals.borrow()[self.slots[g as usize] as usize].clone()
    }

    pub fn global_element(&self, g: u32, i: i32) -> Value {
        self.arrays.borrow()[self.slots[g as usize] as usize].get(i)
    }

    /// A thread to call function `f` with `args` (its parameters' types),
    /// held as parameters are.
    pub fn thread(&self, f: u32, args: Vec<Value>, host: &mut dyn Host) -> Thread {
        let mut t = Thread::default();
        self.enter(&mut t, f, args, host);
        t
    }

    fn enter(&self, t: &mut Thread, f: u32, args: Vec<Value>, host: &mut dyn Host) {
        let func = &self.program.functions[f as usize];
        let mut locals = args;
        for (v, &ty) in locals.iter().zip(&func.params) {
            hold(host, ty, &Value::Handle(0), v);
        }
        locals.resize(func.locals.len(), Value::Unset);
        let arrays = func.arrays.iter().map(|&ty| Array::new(ty)).collect();
        t.frames.push(Frame { function: f, pc: 0, locals, arrays });
    }

    /// Runs `t` until it ends or waits, at most `limit` operations.
    pub fn run(&self, t: &mut Thread, host: &mut dyn Host, limit: u32) -> Outcome {
        let program = self.program.clone();
        let mut count = 0u32;
        loop {
            if count >= limit {
                return Outcome::Limit;
            }
            count += 1;
            let Some(frame) = t.frames.last_mut() else { return Outcome::Done(Value::Unset) };
            let func = &program.functions[frame.function as usize];
            let pc = frame.pc as usize;
            frame.pc += 1;
            let op = func.code[pc];
            let at = || (func.name.clone(), func.lines.get(pc).copied().unwrap_or(0));
            let fault = |unset: bool| {
                let (function, line) = at();
                Outcome::Fault(if unset { Fault::Unset { function, line } } else { Fault::DivisionByZero { function, line } })
            };
            let null = || {
                let (function, line) = at();
                Outcome::Fault(Fault::Null { function, line })
            };
            let s = &mut t.stack;
            macro_rules! pop {
                () => {
                    s.pop().expect("the stack")
                };
            }
            macro_rules! int {
                () => {
                    match pop!() {
                        Value::Int(i) => i,
                        v => panic!("an integer, not {v:?}"),
                    }
                };
            }
            macro_rules! object {
                () => {
                    match pop!() {
                        Value::Object(Some(o)) => o,
                        Value::Object(None) => return null(),
                        v => panic!("an object, not {v:?}"),
                    }
                };
            }
            macro_rules! real {
                () => {
                    match pop!() {
                        Value::Real(r) => r,
                        v => panic!("a real, not {v:?}"),
                    }
                };
            }
            match op {
                Op::Int(i) => s.push(Value::Int(i)),
                Op::Real(r) => s.push(Value::Real(r)),
                Op::Bool(b) => s.push(Value::Bool(b)),
                Op::Str(i) => s.push(Value::Str(Some(program.strings[i as usize].clone()))),
                Op::Zero(ty) => s.push(ty.zero()),
                Op::Code(f) => s.push(Value::Code(Some(f))),
                Op::Local(i) => {
                    let v = frame.locals[i as usize].clone();
                    if v == Value::Unset {
                        return fault(true);
                    }
                    s.push(v);
                }
                Op::SetLocal(i) => {
                    let v = pop!();
                    let old = std::mem::replace(&mut frame.locals[i as usize], v.clone());
                    hold(host, func.locals[i as usize], &old, &v);
                }
                Op::Global(g) => {
                    let v = self.global(g);
                    if v == Value::Unset {
                        return fault(true);
                    }
                    s.push(v);
                }
                Op::SetGlobal(g) => {
                    let v = pop!();
                    let old = std::mem::replace(&mut self.globals.borrow_mut()[self.slots[g as usize] as usize], v.clone());
                    hold(host, program.globals[g as usize].ty, &old, &v);
                    if old != v {
                        host.global_changed(self, g, &v);
                    }
                }
                Op::LocalArray(a) => {
                    let i = int!();
                    s.push(frame.arrays[a as usize].get(i));
                }
                Op::SetLocalArray(a) => {
                    let v = pop!();
                    let i = int!();
                    let array = &mut frame.arrays[a as usize];
                    let ty = array.ty;
                    if let Some(old) = array.set(i, v.clone()) {
                        hold(host, ty, &old, &v);
                    }
                }
                Op::GlobalArray(g) => {
                    let i = int!();
                    s.push(self.global_element(g, i));
                }
                Op::SetGlobalArray(g) => {
                    let v = pop!();
                    let i = int!();
                    let old = self.arrays.borrow_mut()[self.slots[g as usize] as usize].set(i, v.clone());
                    if let Some(old) = old {
                        hold(host, program.globals[g as usize].ty, &old, &v);
                    }
                }
                Op::I2R => {
                    let i = int!();
                    s.push(Value::Real((self.reals.from_int)(i as u32)));
                }
                Op::AddI | Op::SubI | Op::MulI | Op::DivI | Op::ModI => {
                    let b = int!();
                    let a = int!();
                    let r = match op {
                        Op::AddI => a.wrapping_add(b),
                        Op::SubI => a.wrapping_sub(b),
                        Op::MulI => a.wrapping_mul(b),
                        Op::DivI if b == 0 => return fault(false),
                        // i32::MIN / -1: the game's idiv faults (the
                        // process ends); here it wraps.
                        Op::DivI => a.wrapping_div(b),
                        _ if b == 0 => 0,
                        _ => a.wrapping_rem(b),
                    };
                    s.push(Value::Int(r));
                }
                Op::AddR | Op::SubR | Op::MulR | Op::DivR => {
                    let b = real!();
                    let a = real!();
                    let r = match op {
                        Op::AddR => (self.reals.add)(a, b),
                        Op::SubR => (self.reals.sub)(a, b),
                        Op::MulR => (self.reals.mul)(a, b),
                        _ if b & 0x7FFF_FFFF == 0 => return fault(false),
                        _ => (self.reals.div)(a, b),
                    };
                    s.push(Value::Real(r));
                }
                Op::Concat => {
                    let b = pop!();
                    let a = pop!();
                    let bytes = |v: &Value| match v {
                        Value::Str(Some(s)) => s.to_vec(),
                        _ => Vec::new(),
                    };
                    let mut r = bytes(&a);
                    r.extend(bytes(&b));
                    s.push(Value::Str(Some(r.into())));
                }
                Op::NegI => {
                    let a = int!();
                    s.push(Value::Int(a.wrapping_neg()));
                }
                Op::NegR => {
                    let a = real!();
                    s.push(Value::Real(a ^ 0x8000_0000));
                }
                Op::Not => {
                    let a = pop!();
                    s.push(Value::Bool(!truth(&a)));
                }
                Op::Eq(c) | Op::Ne(c) => {
                    let b = pop!();
                    let a = pop!();
                    let eq = matches!(op, Op::Eq(_));
                    let r = match (c, &a, &b) {
                        // ==: a difference under 0.001; !=: the bits.
                        (Cmp::Real, Value::Real(x), Value::Real(y)) if eq => {
                            let d = (self.reals.sub)(*x, *y) & 0x7FFF_FFFF;
                            f32::from_bits(d) < f32::from_bits(0x3A83_126F)
                        }
                        (Cmp::Bool, _, _) => truth(&a) == truth(&b),
                        _ => a == b,
                    };
                    s.push(Value::Bool(r == eq));
                }
                Op::LtI | Op::LeI | Op::GtI | Op::GeI => {
                    let b = int!();
                    let a = int!();
                    s.push(Value::Bool(match op {
                        Op::LtI => a < b,
                        Op::LeI => a <= b,
                        Op::GtI => a > b,
                        _ => a >= b,
                    }));
                }
                Op::LtR | Op::LeR | Op::GtR | Op::GeR => {
                    let b = f32::from_bits(real!());
                    let a = f32::from_bits(real!());
                    s.push(Value::Bool(match op {
                        Op::LtR => a < b,
                        Op::LeR => a <= b,
                        Op::GtR => a > b,
                        _ => a >= b,
                    }));
                }
                Op::Jump(to) => frame.pc = to,
                Op::JumpIfFalse(to) => {
                    if !truth(&pop!()) {
                        frame.pc = to;
                    }
                }
                Op::JumpIfTrue(to) => {
                    if truth(&pop!()) {
                        frame.pc = to;
                    }
                }
                Op::AndJump(to) | Op::OrJump(to) => {
                    let v = truth(s.last().expect("the stack"));
                    if v == matches!(op, Op::OrJump(_)) {
                        frame.pc = to;
                    } else {
                        s.pop();
                    }
                }
                Op::Pop => {
                    s.pop();
                }
                Op::Call(f) => {
                    let n = program.functions[f as usize].params.len();
                    let args = s.split_off(s.len() - n);
                    self.enter(t, f, args, host);
                }
                Op::Native(n) => {
                    let native = &program.natives[n as usize];
                    let args = s.split_off(s.len() - native.params.len());
                    let returns = native.returns;
                    match host.native(self, n, args) {
                        Ok(v) => {
                            if returns != Ty::Nothing {
                                t.stack.push(v);
                            }
                        }
                        Err(Stop::Sleep(v)) => {
                            if returns != Ty::Nothing {
                                t.stack.push(v);
                            }
                            return Outcome::Slept;
                        }
                        Err(Stop::Abort) => return Outcome::Aborted,
                    }
                }
                Op::Execute => {
                    if let Value::Code(Some(f)) = pop!()
                        && let Err(Stop::Abort) = host.execute(self, f)
                    {
                        return Outcome::Aborted;
                    }
                }
                Op::New(c) => {
                    let class = &program.classes[c as usize];
                    let o = Rc::new(Object {
                        class: c,
                        fields: RefCell::new(class.fields.iter().map(|t| t.zero()).collect()),
                        arrays: RefCell::new(class.arrays.iter().map(|&t| Array::new(t)).collect()),
                        number: Cell::new(0),
                    });
                    let mut families = self.families.borrow_mut();
                    let f = &mut families[class.family as usize];
                    let n = match f.free.pop() {
                        Some(n) => n,
                        None => {
                            f.objects.push(None);
                            f.objects.len() as u32
                        }
                    };
                    f.objects[n as usize - 1] = Some(o.clone());
                    o.number.set(n);
                    s.push(Value::Object(Some(o)));
                }
                Op::Field(i) => {
                    let o = object!();
                    let v = o.fields.borrow()[i as usize].clone();
                    t.stack.push(v);
                }
                Op::SetField(i) => {
                    let v = pop!();
                    let o = object!();
                    let old = std::mem::replace(&mut o.fields.borrow_mut()[i as usize], v.clone());
                    hold(host, program.classes[o.class as usize].fields[i as usize], &old, &v);
                }
                Op::FieldArray(a) => {
                    let i = int!();
                    let o = object!();
                    let v = o.arrays.borrow()[a as usize].get(i);
                    t.stack.push(v);
                }
                Op::SetFieldArray(a) => {
                    let v = pop!();
                    let i = int!();
                    let o = object!();
                    let mut arrays = o.arrays.borrow_mut();
                    let array = &mut arrays[a as usize];
                    let ty = array.ty;
                    if let Some(old) = array.set(i, v.clone()) {
                        hold(host, ty, &old, &v);
                    }
                }
                Op::CallMethod { slot, args } => {
                    let at = s.len() - args as usize - 1;
                    let f = match &s[at] {
                        Value::Object(Some(o)) => program.classes[o.class as usize].methods[slot as usize],
                        Value::Object(None) => return null(),
                        v => panic!("an object, not {v:?}"),
                    };
                    let args = s.split_off(at);
                    self.enter(t, f, args, host);
                }
                Op::Number => {
                    let n = match pop!() {
                        Value::Object(Some(o)) => o.number.get(),
                        _ => 0,
                    };
                    s.push(Value::Int(n as i32));
                }
                Op::At(f) => {
                    let n = int!();
                    let o = if n > 0 { self.families.borrow()[f as usize].objects.get(n as usize - 1).cloned().flatten() } else { None };
                    s.push(Value::Object(o));
                }
                Op::Release => {
                    let o = object!();
                    let n = o.number.replace(0);
                    if n > 0 {
                        let mut families = self.families.borrow_mut();
                        let f = &mut families[program.classes[o.class as usize].family as usize];
                        f.objects[n as usize - 1] = None;
                        f.free.push(n);
                    }
                }
                Op::TypeId => {
                    let o = object!();
                    t.stack.push(Value::Int(program.classes[o.class as usize].type_id));
                }
                Op::Cast(c) => {
                    let v = match pop!() {
                        Value::Object(Some(o)) => {
                            let mut k = Some(o.class);
                            while let Some(x) = k.filter(|&x| x != c) {
                                k = program.classes[x as usize].parent;
                            }
                            k.map(|_| o)
                        }
                        _ => None,
                    };
                    s.push(Value::Object(v));
                }
                Op::Return | Op::ReturnValue => {
                    let v = if op == Op::ReturnValue { pop!() } else { Value::Unset };
                    let frame = t.frames.pop().expect("a frame");
                    // Only the parameters let go (the game's leak of
                    // locals).
                    for (v, &ty) in frame.locals.iter().zip(&func.params) {
                        hold(host, ty, v, &Value::Handle(0));
                    }
                    if t.frames.is_empty() {
                        return Outcome::Done(v);
                    }
                    if func.returns != Ty::Nothing {
                        t.stack.push(v);
                    }
                }
            }
        }
    }
}

/// A run's state as bytes (a saved game), read back by a VM of the same
/// program: values, arrays, objects, threads, globals. Handles are kept
/// as their ids (the game's save keeps its handles, and what they're held
/// by). Objects go in a table, each once: its class and number, then the
/// rest (which refers to objects by their place in it), then each
/// object's fields, so one held in several places, or in itself, comes
/// back so.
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
                self.values(w, &f.locals);
                u32(w, f.arrays.len() as u32);
                f.arrays.iter().for_each(|a| self.values(w, &a.elems));
            }
            self.values(w, &t.stack);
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
                8 => Value::Code(Some(r.u32()?)),
                9 => Value::Object(None),
                10 => Value::Object(Some(self.objects.get(r.u32()? as usize).ok_or("an object the save hasn't")?.clone())),
                t => return Err(format!("a value of kind {t}")),
            })
        }

        fn values(&self, r: &mut Reader) -> Result<Vec<Value>, String> {
            (0..r.u32()?).map(|_| self.value(r)).collect()
        }

        fn thread(&self, r: &mut Reader) -> Result<Thread, String> {
            let program = self.program;
            let mut frames = Vec::new();
            for _ in 0..r.u32()? {
                let function = r.u32()?;
                let func = program.functions.get(function as usize).ok_or("a function the program hasn't")?;
                let pc = r.u32()?;
                if pc as usize >= func.code.len() {
                    return Err(format!("{} has no operation {pc}", func.name));
                }
                let locals = self.values(r)?;
                let n = r.u32()? as usize;
                if n != func.arrays.len() || locals.len() != func.locals.len() {
                    return Err(format!("{}'s locals aren't those saved", func.name));
                }
                let arrays = func.arrays.iter().map(|&ty| Ok(Array { elems: self.values(r)?, ty })).collect::<Result<_, String>>()?;
                frames.push(Frame { function, pc, locals, arrays });
            }
            Ok(Thread { frames, stack: self.values(r)? })
        }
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
                let class = program.classes.get(c as usize).ok_or("a class the program hasn't")?;
                l.objects.push(Rc::new(Object {
                    class: c,
                    fields: RefCell::new(class.fields.iter().map(|t| t.zero()).collect()),
                    arrays: RefCell::new(class.arrays.iter().map(|&t| Array::new(t)).collect()),
                    number: Cell::new(r.u32()?),
                }));
            }
            self.initialized.set(r.u32()? != 0);
            let globals = l.values(r)?;
            if globals.len() != self.globals.borrow().len() {
                return Err("the globals aren't those saved".into());
            }
            *self.globals.borrow_mut() = globals;
            let n = r.u32()? as usize;
            {
                let mut arrays = self.arrays.borrow_mut();
                if n != arrays.len() {
                    return Err("the global arrays aren't those saved".into());
                }
                for a in arrays.iter_mut() {
                    a.elems = l.values(r)?;
                }
            }
            let n = r.u32()? as usize;
            if n != program.families as usize {
                return Err("the families aren't those saved".into());
            }
            let mut families = Vec::new();
            for _ in 0..n {
                let objects = l.values(r)?.into_iter().map(|v| match v {
                    Value::Object(o) => Ok(o),
                    _ => Err("a family's member that isn't an object".to_string()),
                }).collect::<Result<_, _>>()?;
                let free = (0..r.u32()?).map(|_| r.u32()).collect::<Result<_, _>>()?;
                families.push(Family { objects, free });
            }
            *self.families.borrow_mut() = families;
            let threads = (0..r.u32()?).map(|_| l.thread(r)).collect::<Result<Vec<_>, _>>()?;
            for o in &l.objects {
                let fields = l.values(r)?;
                let class = &program.classes[o.class as usize];
                if fields.len() != class.fields.len() {
                    return Err(format!("{}'s fields aren't those saved", class.name));
                }
                *o.fields.borrow_mut() = fields;
                let n = r.u32()? as usize;
                if n != class.arrays.len() {
                    return Err(format!("{}'s arrays aren't those saved", class.name));
                }
                for a in o.arrays.borrow_mut().iter_mut() {
                    a.elems = l.values(r)?;
                }
            }
            Ok(threads)
        }
    }
}
