//! The verifier: a program is run only once it's passed (a `.jvm` is a
//! file from outside: one that doesn't pass is refused, and the map runs
//! on the game's VM). What it makes sure of:
//!
//! - every index is in its range: a function, native, global, string,
//!   class, family, field, array, method slot, register, jump's target;
//! - every register is of one type, and each operation reads and writes
//!   registers of the types it wants (an object where an object of its
//!   class, or of a child of it, goes);
//! - a call's arguments are in registers of its parameters' types, its
//!   value goes where its type goes (or nowhere);
//! - classes are a tree (no class its own parent), a child's fields,
//!   arrays and method slots its parent's first, each slot's method the
//!   same in its parameters and value as its parent's (so a method called
//!   on an object of a child is called as on one of the parent);
//! - no function's code runs off its end.
//!
//! What it can't (a variable read before it's set, an object null, a
//! division by zero) the VM finds as it runs, as the game does: the thread
//! ends with a fault. So a verified program doesn't panic the VM.

use crate::vm::{Bin, Cmp, Function, NONE, Op, Program, Reg, Ty, Un};

/// Why the program doesn't pass, if it doesn't.
pub fn program(p: &Program) -> Result<(), String> {
    let ty = |t: Ty, what: &dyn Fn() -> String| match t {
        Ty::Object(c) if c as usize >= p.classes.len() => Err(format!("{}: an object of class {c}, which there isn't", what())),
        _ => Ok(()),
    };
    let value = |t: Ty, what: &dyn Fn() -> String| {
        ty(t, what)?;
        if t == Ty::Nothing { Err(format!("{}: of type nothing", what())) } else { Ok(()) }
    };
    for n in &p.natives {
        for &t in n.params.iter().chain([&n.returns]) {
            if matches!(t, Ty::Object(_)) {
                return Err(format!("native {}: an object, which the game doesn't know", n.name));
            }
        }
        for &t in &n.params {
            value(t, &|| format!("native {}'s parameter", n.name))?;
        }
    }
    for g in &p.globals {
        value(g.ty, &|| format!("global {}", g.name))?;
    }
    for (i, c) in p.classes.iter().enumerate() {
        let what = || format!("class {}", c.name);
        for &t in c.fields.iter().chain(&c.arrays) {
            value(t, &what)?;
        }
        match c.parent {
            Some(q) => {
                let parent = p.classes.get(q as usize).ok_or_else(|| format!("{}: a parent there isn't", what()))?;
                // A tree: going up ends.
                let mut k = Some(q);
                for _ in 0..=p.classes.len() {
                    match k {
                        Some(x) if x as usize == i => return Err(format!("{}: its own parent", what())),
                        Some(x) => k = p.classes[x as usize].parent,
                        None => break,
                    }
                }
                if k.is_some() {
                    return Err(format!("{}: its parents go round", what()));
                }
                if c.family != parent.family {
                    return Err(format!("{}: of another family than its parent", what()));
                }
                if !c.fields.starts_with(&parent.fields) || !c.arrays.starts_with(&parent.arrays) || c.methods.len() < parent.methods.len() {
                    return Err(format!("{}: its parent's fields, arrays and methods aren't its first", what()));
                }
            }
            None if c.family >= p.families => return Err(format!("{}: a family there isn't", what())),
            None => {}
        }
        for (slot, &f) in c.methods.iter().enumerate() {
            let m = p.functions.get(f as usize).ok_or_else(|| format!("{}: a method there isn't", what()))?;
            match m.params.first() {
                Some(&Ty::Object(o)) if is_a(p, i as u32, o) => {}
                _ => return Err(format!("{}: method {} doesn't take one of it first", what(), m.name)),
            }
            if let Some(&g) = c.parent.and_then(|q| p.classes[q as usize].methods.get(slot)) {
                let pm = &p.functions[g as usize];
                if pm.params[1..] != m.params[1..] || pm.returns != m.returns {
                    return Err(format!("{}: method {} isn't as its parent's {}", what(), m.name, pm.name));
                }
            }
        }
    }
    for f in &p.functions {
        function(p, f, &value).map_err(|e| format!("{}: {e}", f.name))?;
    }
    match p.functions.get(p.init as usize) {
        Some(f) if f.params.is_empty() => Ok(()),
        _ => Err("the globals' function there isn't, or it takes something".into()),
    }
}

/// Whether class `c` is `q` or one of its children (the classes a tree).
fn is_a(p: &Program, mut c: u32, q: u32) -> bool {
    for _ in 0..=p.classes.len() {
        if c == q {
            return true;
        }
        match p.classes.get(c as usize).and_then(|x| x.parent) {
            Some(x) => c = x,
            None => return false,
        }
    }
    false
}

/// Whether a value of type `from` goes where one of `to` does.
fn fits(p: &Program, from: Ty, to: Ty) -> bool {
    match (from, to) {
        (Ty::Object(a), Ty::Object(b)) => is_a(p, a, b),
        _ => from == to && from != Ty::Nothing,
    }
}

type ValueCheck<'a> = dyn Fn(Ty, &dyn Fn() -> String) -> Result<(), String> + 'a;

fn function(p: &Program, f: &Function, value: &ValueCheck) -> Result<(), String> {
    for &t in f.params.iter().chain(&f.regs).chain(&f.arrays) {
        value(t, &|| "a value".into())?;
    }
    if f.returns != Ty::Nothing {
        value(f.returns, &|| "its value".into())?;
    }
    if !f.regs.starts_with(&f.params) || (f.vars as usize) < f.params.len() || f.vars as usize > f.regs.len() {
        return Err("its parameters aren't its first registers, its variables in them".into());
    }
    if f.regs.len() >= NONE as usize {
        return Err("too many registers".into());
    }
    if !f.lines.is_empty() && f.lines.len() != f.code.len() {
        return Err("lines not one an operation".into());
    }
    match f.code.last() {
        Some(Op::Jump { .. } | Op::Return | Op::ReturnValue { .. }) => {}
        _ => return Err("its code runs off its end".into()),
    }
    for (pc, &op) in f.code.iter().enumerate() {
        check(p, f, op).map_err(|e| format!("operation {pc} ({op:?}): {e}"))?;
    }
    Ok(())
}

fn check(p: &Program, f: &Function, op: Op) -> Result<(), String> {
    let reg = |r: Reg| f.regs.get(r as usize).copied().ok_or_else(|| format!("no register {r}"));
    // `r` is of type `t` (read: a `t` wanted).
    let is = |r: Reg, t: Ty| {
        let have = reg(r)?;
        if fits(p, have, t) { Ok(()) } else { Err(format!("register {r} a {have:?}, not a {t:?}")) }
    };
    // A `t` goes into `r`.
    let into = |r: Reg, t: Ty| {
        let have = reg(r)?;
        if fits(p, t, have) { Ok(()) } else { Err(format!("a {t:?} into register {r}, a {have:?}")) }
    };
    let object = |r: Reg| match reg(r)? {
        Ty::Object(c) => Ok(&p.classes[c as usize]),
        t => Err(format!("register {r} a {t:?}, not an object")),
    };
    let global = |g: u32, array: bool| match p.globals.get(g as usize) {
        Some(x) if x.array == array => Ok(x.ty),
        Some(x) => Err(format!("global {} {} an array", x.name, if array { "isn't" } else { "is" })),
        None => Err(format!("no global {g}")),
    };
    let local = |a: u16| f.arrays.get(a as usize).copied().ok_or_else(|| format!("no local array {a}"));
    let target = |to: u32| if (to as usize) < f.code.len() { Ok(()) } else { Err(format!("no operation {to}")) };
    // A call: its arguments from `args`, its value into `d`.
    let call = |params: &[Ty], returns: Ty, args: Reg, d: Reg| {
        for (k, &t) in params.iter().enumerate() {
            let r = (args as usize + k).try_into().map_err(|_| "an argument past the registers".to_string())?;
            is(r, t)?;
        }
        match (d, returns) {
            (NONE, _) => Ok(()),
            (_, Ty::Nothing) => Err("a value of nothing kept".into()),
            (d, t) => into(d, t),
        }
    };
    match op {
        Op::Int { d, .. } => into(d, Ty::Int),
        Op::Real { d, r } => {
            if r as usize >= p.reals.len() {
                return Err(format!("no real {r}"));
            }
            into(d, Ty::Real)
        }
        Op::Bool { d, .. } => into(d, Ty::Bool),
        Op::Str { d, s } => {
            if s as usize >= p.strings.len() {
                return Err(format!("no string {s}"));
            }
            into(d, Ty::Str)
        }
        Op::Null { d } => reg(d).map(drop),
        Op::Code { d, f: g } => {
            match p.functions.get(g as usize) {
                Some(x) if x.params.is_empty() => {}
                _ => return Err(format!("no function {g} taking nothing")),
            }
            into(d, Ty::Code)
        }
        Op::Move { d, s } => into(d, reg(s)?),
        Op::Global { d, g } => into(d, global(g, false)?),
        Op::SetGlobal { g, s } => is(s, global(g, false)?),
        Op::GlobalArray { d, g, i } => {
            is(i, Ty::Int)?;
            into(d, global(g, true)?)
        }
        Op::SetGlobalArray { g, i, s } => {
            is(i, Ty::Int)?;
            is(s, global(g, true)?)
        }
        Op::LocalArray { d, a, i } => {
            is(i, Ty::Int)?;
            into(d, local(a)?)
        }
        Op::SetLocalArray { a, i, s } => {
            is(i, Ty::Int)?;
            is(s, local(a)?)
        }
        Op::Unary { op, d, s } => {
            let (a, r) = match op {
                Un::I2R => (Ty::Int, Ty::Real),
                Un::NegI => (Ty::Int, Ty::Int),
                Un::NegR => (Ty::Real, Ty::Real),
                Un::Not => (Ty::Bool, Ty::Bool),
            };
            is(s, a)?;
            into(d, r)
        }
        Op::Binary { op, d, a, b } => {
            let (x, r) = match op {
                Bin::AddI | Bin::SubI | Bin::MulI | Bin::DivI | Bin::ModI => (Some(Ty::Int), Ty::Int),
                Bin::AddR | Bin::SubR | Bin::MulR | Bin::DivR => (Some(Ty::Real), Ty::Real),
                Bin::Concat => (Some(Ty::Str), Ty::Str),
                Bin::LtI | Bin::LeI | Bin::GtI | Bin::GeI => (Some(Ty::Int), Ty::Bool),
                Bin::LtR | Bin::LeR | Bin::GtR | Bin::GeR => (Some(Ty::Real), Ty::Bool),
                Bin::Eq(c) | Bin::Ne(c) => (
                    match c {
                        Cmp::Int => Some(Ty::Int),
                        Cmp::Real => Some(Ty::Real),
                        Cmp::Bool => Some(Ty::Bool),
                        Cmp::Str => Some(Ty::Str),
                        Cmp::Handle => Some(Ty::Handle),
                        Cmp::Code => Some(Ty::Code),
                        Cmp::Object => None,
                    },
                    Ty::Bool,
                ),
            };
            match x {
                Some(t) => {
                    is(a, t)?;
                    is(b, t)?;
                }
                None => {
                    object(a)?;
                    object(b)?;
                }
            }
            into(d, r)
        }
        Op::Jump { to } => target(to),
        Op::JumpIf { c, to } | Op::JumpIfNot { c, to } => {
            is(c, Ty::Bool)?;
            target(to)
        }
        Op::Call { f: g, args, d } => {
            let x = p.functions.get(g as usize).ok_or_else(|| format!("no function {g}"))?;
            call(&x.params, x.returns, args, d)
        }
        Op::Native { n, args, d } => {
            let x = p.natives.get(n as usize).ok_or_else(|| format!("no native {n}"))?;
            call(&x.params, x.returns, args, d)
        }
        Op::CallMethod { slot, args, d } => {
            let c = object(args)?;
            let &g = c.methods.get(slot as usize).ok_or_else(|| format!("{} has no method {slot}", c.name))?;
            let x = &p.functions[g as usize];
            call(&x.params, x.returns, args, d)
        }
        Op::Return => Ok(()),
        Op::ReturnValue { s } if f.returns != Ty::Nothing => is(s, f.returns),
        Op::ReturnValue { .. } => Err("a value of a function returning nothing".into()),
        Op::New { d, class } => {
            if class as usize >= p.classes.len() {
                return Err(format!("no class {class}"));
            }
            into(d, Ty::Object(class))
        }
        Op::Field { d, o, i } => {
            let c = object(o)?;
            into(d, *c.fields.get(i as usize).ok_or_else(|| format!("{} has no field {i}", c.name))?)
        }
        Op::SetField { o, i, s } => {
            let c = object(o)?;
            is(s, *c.fields.get(i as usize).ok_or_else(|| format!("{} has no field {i}", c.name))?)
        }
        Op::FieldArray { d, o, a, i } => {
            let c = object(o)?;
            is(i, Ty::Int)?;
            into(d, *c.arrays.get(a as usize).ok_or_else(|| format!("{} has no array {a}", c.name))?)
        }
        Op::SetFieldArray { o, a, i, s } => {
            let c = object(o)?;
            is(i, Ty::Int)?;
            is(s, *c.arrays.get(a as usize).ok_or_else(|| format!("{} has no array {a}", c.name))?)
        }
        Op::Number { d, o } | Op::TypeId { d, o } => {
            object(o)?;
            into(d, Ty::Int)
        }
        Op::At { d, family, i } => {
            is(i, Ty::Int)?;
            // Any of the family: its root's type.
            let root = p.classes.iter().position(|c| c.parent.is_none() && c.family == family).ok_or_else(|| format!("no family {family}"))?;
            into(d, Ty::Object(root as u32))
        }
        Op::Release { o } => object(o).map(drop),
        Op::Cast { d, s, class } => {
            object(s)?;
            if class as usize >= p.classes.len() {
                return Err(format!("no class {class}"));
            }
            into(d, Ty::Object(class))
        }
        Op::Execute { c } => is(c, Ty::Code),
    }
}
