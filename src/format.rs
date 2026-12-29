//! A program as bytes: what a map carries for the VM (wc3-build writes
//! it, wc3-run reads it). `JVM` and a version, then the program's parts,
//! little-endian; a version not this one isn't read (the map's script is
//! then the game's `war3map.j`). A program read is verified
//! ([`crate::verify`]) before it's given: one that doesn't pass isn't.

use crate::vm::{Bin, Class, Cmp, Function, Global, Native, Op, Program, Reg, Ty, Un};

pub const MAGIC: &[u8; 4] = b"JVM\0";
pub const VERSION: u32 = 5;

struct W(Vec<u8>);

impl W {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u32(&mut self, v: u32) {
        self.0.extend(v.to_le_bytes());
    }
    fn bytes(&mut self, b: &[u8]) {
        self.u32(b.len() as u32);
        self.0.extend(b);
    }
    fn str(&mut self, s: &str) {
        self.bytes(s.as_bytes());
    }
    fn ty(&mut self, t: Ty) {
        match t {
            Ty::Int => self.u8(0),
            Ty::Real => self.u8(1),
            Ty::Bool => self.u8(2),
            Ty::Str => self.u8(3),
            Ty::Code => self.u8(4),
            Ty::Handle => self.u8(5),
            Ty::Object(c) => {
                self.u8(6);
                self.u32(c);
            }
            Ty::Nothing => self.u8(7),
        }
    }
    fn tys(&mut self, ts: &[Ty]) {
        self.u32(ts.len() as u32);
        ts.iter().for_each(|&t| self.ty(t));
    }
    fn u32s(&mut self, vs: &[u32]) {
        self.u32(vs.len() as u32);
        vs.iter().for_each(|&v| self.u32(v));
    }
}

const CMPS: [Cmp; 7] = [Cmp::Int, Cmp::Real, Cmp::Bool, Cmp::Str, Cmp::Handle, Cmp::Code, Cmp::Object];
const UNS: [Un; 4] = [Un::I2R, Un::NegI, Un::NegR, Un::Not];
const BINS: [Bin; 18] = [
    Bin::AddI,
    Bin::AddR,
    Bin::Concat,
    Bin::SubI,
    Bin::SubR,
    Bin::MulI,
    Bin::MulR,
    Bin::DivI,
    Bin::DivR,
    Bin::ModI,
    Bin::LtI,
    Bin::LeI,
    Bin::GtI,
    Bin::GeI,
    Bin::LtR,
    Bin::LeR,
    Bin::GtR,
    Bin::GeR,
];

/// An operation of two values: its number (a comparison's 100 on for
/// `==`, 200 on for `!=`, its kind after).
fn bin_code(b: Bin) -> u32 {
    let cmp = |c| CMPS.iter().position(|&x| x == c).unwrap() as u32;
    match b {
        Bin::Eq(c) => 100 + cmp(c),
        Bin::Ne(c) => 200 + cmp(c),
        b => BINS.iter().position(|&x| x == b).unwrap() as u32,
    }
}

/// Each operation: its number, then what it has, a u32 each.
fn op(w: &mut W, op: &Op) {
    let r = |x: Reg| x as u32;
    let (n, args): (u8, Vec<u32>) = match *op {
        Op::Int { d, v } => (0, vec![r(d), v as u32]),
        Op::Real { d, r: i } => (1, vec![r(d), i]),
        Op::Bool { d, v } => (2, vec![r(d), v as u32]),
        Op::Str { d, s } => (3, vec![r(d), s]),
        Op::Null { d } => (4, vec![r(d)]),
        Op::Code { d, f } => (5, vec![r(d), f]),
        Op::Move { d, s } => (6, vec![r(d), r(s)]),
        Op::Global { d, g } => (7, vec![r(d), g]),
        Op::SetGlobal { g, s } => (8, vec![g, r(s)]),
        Op::GlobalArray { d, g, i } => (9, vec![r(d), g, r(i)]),
        Op::SetGlobalArray { g, i, s } => (10, vec![g, r(i), r(s)]),
        Op::LocalArray { d, a, i } => (11, vec![r(d), a as u32, r(i)]),
        Op::SetLocalArray { a, i, s } => (12, vec![a as u32, r(i), r(s)]),
        Op::Unary { op, d, s } => (13, vec![UNS.iter().position(|&x| x == op).unwrap() as u32, r(d), r(s)]),
        Op::Binary { op, d, a, b } => (14, vec![bin_code(op), r(d), r(a), r(b)]),
        Op::Jump { to } => (15, vec![to]),
        Op::JumpIf { c, to } => (16, vec![r(c), to]),
        Op::JumpIfNot { c, to } => (17, vec![r(c), to]),
        Op::Call { f, args, d } => (18, vec![f, r(args), r(d)]),
        Op::Native { n, args, d } => (19, vec![n, r(args), r(d)]),
        Op::CallMethod { slot, args, d } => (20, vec![slot as u32, r(args), r(d)]),
        Op::Return => (21, vec![]),
        Op::ReturnValue { s } => (22, vec![r(s)]),
        Op::New { d, class } => (23, vec![r(d), class]),
        Op::Field { d, o, i } => (24, vec![r(d), r(o), i as u32]),
        Op::SetField { o, i, s } => (25, vec![r(o), i as u32, r(s)]),
        Op::FieldArray { d, o, a, i } => (26, vec![r(d), r(o), a as u32, r(i)]),
        Op::SetFieldArray { o, a, i, s } => (27, vec![r(o), a as u32, r(i), r(s)]),
        Op::Number { d, o } => (28, vec![r(d), r(o)]),
        Op::At { d, family, i } => (29, vec![r(d), family, r(i)]),
        Op::Release { o } => (30, vec![r(o)]),
        Op::TypeId { d, o } => (31, vec![r(d), r(o)]),
        Op::Cast { d, s, class } => (32, vec![r(d), r(s), class]),
        Op::Execute { c } => (33, vec![r(c)]),
    };
    w.u8(n);
    args.iter().for_each(|&a| w.u32(a));
}

impl Program {
    pub fn write(&self) -> Vec<u8> {
        let mut w = W(MAGIC.to_vec());
        w.u32(VERSION);
        w.u32(self.strings.len() as u32);
        self.strings.iter().for_each(|s| w.bytes(s));
        w.u32(self.reals.len() as u32);
        self.reals.iter().flatten().for_each(|&v| w.u32(v as u32));
        w.u32(self.natives.len() as u32);
        for n in &self.natives {
            w.str(&n.name);
            w.tys(&n.params);
            w.ty(n.returns);
        }
        w.u32(self.globals.len() as u32);
        for g in &self.globals {
            w.str(&g.name);
            w.ty(g.ty);
            w.u8(g.array as u8);
            w.u32(g.size);
        }
        w.u32(self.classes.len() as u32);
        for c in &self.classes {
            w.str(&c.name);
            w.u32(c.parent.map_or(0, |p| p + 1));
            w.u32(c.family);
            w.u32(c.type_id as u32);
            w.tys(&c.fields);
            w.tys(&c.arrays);
            w.u32s(&c.methods);
        }
        w.u32(self.families);
        w.u32(self.array_size);
        w.u32(self.functions.len() as u32);
        for f in &self.functions {
            w.str(&f.name);
            w.tys(&f.params);
            w.ty(f.returns);
            w.tys(&f.regs);
            w.u32(f.vars as u32);
            w.tys(&f.arrays);
            w.u32(f.code.len() as u32);
            f.code.iter().for_each(|o| op(&mut w, o));
            w.u32s(&f.lines);
            w.str(&f.file);
            w.u32(f.names.len() as u32);
            f.names.iter().for_each(|n| w.str(n));
        }
        w.u32(self.init);
        w.bytes(&self.script);
        w.0
    }

    /// What [`Program::write`] wrote, verified; an error if it isn't one,
    /// is of another version, or doesn't pass the verifier.
    pub fn read(b: &[u8]) -> Result<Program, String> {
        let mut r = R(b);
        if r.take(4)? != MAGIC {
            return Err("not a program of jass-vm".into());
        }
        let v = r.u32()?;
        if v != VERSION {
            return Err(format!("a program of version {v}, not {VERSION}"));
        }
        let mut p = Program::default();
        for _ in 0..r.u32()? {
            p.strings.push(r.bytes()?.into());
        }
        for _ in 0..r.u32()? {
            p.reals.push([r.u32()? as i32, r.u32()? as i32, r.u32()? as i32]);
        }
        for _ in 0..r.u32()? {
            p.natives.push(Native { name: r.str()?, params: r.tys()?, returns: r.ty()? });
        }
        for _ in 0..r.u32()? {
            p.globals.push(Global { name: r.str()?, ty: r.ty()?, array: r.u8()? != 0, size: r.u32()? });
        }
        for _ in 0..r.u32()? {
            let name = r.str()?;
            let parent = r.u32()?.checked_sub(1);
            p.classes.push(Class { name, parent, family: r.u32()?, type_id: r.u32()? as i32, fields: r.tys()?, arrays: r.tys()?, methods: r.u32s()? });
        }
        p.families = r.u32()?;
        p.array_size = r.u32()?;
        for _ in 0..r.u32()? {
            let (name, params, returns, regs) = (r.str()?, r.tys()?, r.ty()?, r.tys()?);
            let vars = u16::try_from(r.u32()?).map_err(|_| format!("{name}: too many variables"))?;
            let arrays = r.tys()?;
            let code = (0..r.u32()?).map(|_| r.op()).collect::<Result<_, _>>()?;
            let lines = r.u32s()?;
            let file = r.str()?;
            let names = (0..r.u32()?).map(|_| r.str()).collect::<Result<_, _>>()?;
            p.functions.push(Function { name, params, returns, regs, vars, arrays, code, lines, file, names });
        }
        p.init = r.u32()?;
        p.script = r.bytes()?.to_vec();
        if !r.0.is_empty() {
            return Err("bytes after the program".into());
        }
        crate::verify::program(&p)?;
        Ok(p)
    }
}

struct R<'a>(&'a [u8]);

impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let (h, t) = self.0.split_at_checked(n).ok_or("the program ends early")?;
        self.0 = t;
        Ok(h)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn reg(&mut self) -> Result<Reg, String> {
        Reg::try_from(self.u32()?).map_err(|_| "a register past 65535".into())
    }
    fn u16(&mut self) -> Result<u16, String> {
        u16::try_from(self.u32()?).map_err(|_| "an index past 65535".into())
    }
    fn bytes(&mut self) -> Result<&'a [u8], String> {
        let n = self.u32()? as usize;
        self.take(n)
    }
    fn str(&mut self) -> Result<String, String> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|_| "a name that isn't UTF-8".into())
    }
    fn ty(&mut self) -> Result<Ty, String> {
        Ok(match self.u8()? {
            0 => Ty::Int,
            1 => Ty::Real,
            2 => Ty::Bool,
            3 => Ty::Str,
            4 => Ty::Code,
            5 => Ty::Handle,
            6 => Ty::Object(self.u32()?),
            7 => Ty::Nothing,
            t => return Err(format!("a type {t}")),
        })
    }
    fn tys(&mut self) -> Result<Vec<Ty>, String> {
        (0..self.u32()?).map(|_| self.ty()).collect()
    }
    fn u32s(&mut self) -> Result<Vec<u32>, String> {
        (0..self.u32()?).map(|_| self.u32()).collect()
    }
    fn un(&mut self) -> Result<Un, String> {
        let u = self.u32()?;
        UNS.get(u as usize).copied().ok_or_else(|| format!("an operation of one value {u}"))
    }
    fn bin(&mut self) -> Result<Bin, String> {
        let b = self.u32()?;
        let cmp = |c: u32| CMPS.get(c as usize).copied();
        match b {
            100..200 => cmp(b - 100).map(Bin::Eq),
            200..300 => cmp(b - 200).map(Bin::Ne),
            _ => BINS.get(b as usize).copied(),
        }
        .ok_or_else(|| format!("an operation of two values {b}"))
    }
    fn op(&mut self) -> Result<Op, String> {
        Ok(match self.u8()? {
            0 => Op::Int { d: self.reg()?, v: self.u32()? as i32 },
            1 => Op::Real { d: self.reg()?, r: self.u32()? },
            2 => Op::Bool { d: self.reg()?, v: self.u32()? != 0 },
            3 => Op::Str { d: self.reg()?, s: self.u32()? },
            4 => Op::Null { d: self.reg()? },
            5 => Op::Code { d: self.reg()?, f: self.u32()? },
            6 => Op::Move { d: self.reg()?, s: self.reg()? },
            7 => Op::Global { d: self.reg()?, g: self.u32()? },
            8 => Op::SetGlobal { g: self.u32()?, s: self.reg()? },
            9 => Op::GlobalArray { d: self.reg()?, g: self.u32()?, i: self.reg()? },
            10 => Op::SetGlobalArray { g: self.u32()?, i: self.reg()?, s: self.reg()? },
            11 => Op::LocalArray { d: self.reg()?, a: self.u16()?, i: self.reg()? },
            12 => Op::SetLocalArray { a: self.u16()?, i: self.reg()?, s: self.reg()? },
            13 => Op::Unary { op: self.un()?, d: self.reg()?, s: self.reg()? },
            14 => Op::Binary { op: self.bin()?, d: self.reg()?, a: self.reg()?, b: self.reg()? },
            15 => Op::Jump { to: self.u32()? },
            16 => Op::JumpIf { c: self.reg()?, to: self.u32()? },
            17 => Op::JumpIfNot { c: self.reg()?, to: self.u32()? },
            18 => Op::Call { f: self.u32()?, args: self.reg()?, d: self.reg()? },
            19 => Op::Native { n: self.u32()?, args: self.reg()?, d: self.reg()? },
            20 => Op::CallMethod { slot: self.u16()?, args: self.reg()?, d: self.reg()? },
            21 => Op::Return,
            22 => Op::ReturnValue { s: self.reg()? },
            23 => Op::New { d: self.reg()?, class: self.u32()? },
            24 => Op::Field { d: self.reg()?, o: self.reg()?, i: self.u16()? },
            25 => Op::SetField { o: self.reg()?, i: self.u16()?, s: self.reg()? },
            26 => Op::FieldArray { d: self.reg()?, o: self.reg()?, a: self.u16()?, i: self.reg()? },
            27 => Op::SetFieldArray { o: self.reg()?, a: self.u16()?, i: self.reg()?, s: self.reg()? },
            28 => Op::Number { d: self.reg()?, o: self.reg()? },
            29 => Op::At { d: self.reg()?, family: self.u32()?, i: self.reg()? },
            30 => Op::Release { o: self.reg()? },
            31 => Op::TypeId { d: self.reg()?, o: self.reg()? },
            32 => Op::Cast { d: self.reg()?, s: self.reg()?, class: self.u32()? },
            33 => Op::Execute { c: self.reg()? },
            n => return Err(format!("an operation {n}")),
        })
    }
}
