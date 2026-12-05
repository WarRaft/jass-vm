//! A program as bytes: what a map carries for the VM (wc3-build writes
//! it, wc3-run reads it). `JVM` and a version, then the program's parts,
//! little-endian; a version not this one isn't read (the map's script is
//! then the game's `war3map.j`).

use crate::vm::{Class, Cmp, Function, Global, Native, Op, Program, Ty};

pub const MAGIC: &[u8; 4] = b"JVM\0";
pub const VERSION: u32 = 1;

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
        self.u8(ty_code(t));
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

fn ty_code(t: Ty) -> u8 {
    match t {
        Ty::Int => 0,
        Ty::Real => 1,
        Ty::Bool => 2,
        Ty::Str => 3,
        Ty::Code => 4,
        Ty::Handle => 5,
        Ty::Object => 6,
        Ty::Nothing => 7,
    }
}

fn cmp_code(c: Cmp) -> u8 {
    match c {
        Cmp::Int => 0,
        Cmp::Real => 1,
        Cmp::Bool => 2,
        Cmp::Str => 3,
        Cmp::Handle => 4,
        Cmp::Code => 5,
        Cmp::Object => 6,
    }
}

/// Each operation: its number, then what it has (a u32 each; a type or a
/// comparison a u32 too).
fn op(w: &mut W, op: &Op) {
    let (n, args): (u8, Vec<u32>) = match *op {
        Op::Int(v) => (0, vec![v as u32]),
        Op::Real(v) => (1, vec![v]),
        Op::Bool(v) => (2, vec![v as u32]),
        Op::Str(v) => (3, vec![v]),
        Op::Zero(t) => (4, vec![ty_code(t) as u32]),
        Op::Code(v) => (5, vec![v]),
        Op::Local(v) => (6, vec![v as u32]),
        Op::SetLocal(v) => (7, vec![v as u32]),
        Op::Global(v) => (8, vec![v]),
        Op::SetGlobal(v) => (9, vec![v]),
        Op::LocalArray(v) => (10, vec![v as u32]),
        Op::SetLocalArray(v) => (11, vec![v as u32]),
        Op::GlobalArray(v) => (12, vec![v]),
        Op::SetGlobalArray(v) => (13, vec![v]),
        Op::I2R => (14, vec![]),
        Op::AddI => (15, vec![]),
        Op::AddR => (16, vec![]),
        Op::Concat => (17, vec![]),
        Op::SubI => (18, vec![]),
        Op::SubR => (19, vec![]),
        Op::MulI => (20, vec![]),
        Op::MulR => (21, vec![]),
        Op::DivI => (22, vec![]),
        Op::DivR => (23, vec![]),
        Op::ModI => (24, vec![]),
        Op::NegI => (25, vec![]),
        Op::NegR => (26, vec![]),
        Op::Not => (27, vec![]),
        Op::Eq(c) => (28, vec![cmp_code(c) as u32]),
        Op::Ne(c) => (29, vec![cmp_code(c) as u32]),
        Op::LtI => (30, vec![]),
        Op::LeI => (31, vec![]),
        Op::GtI => (32, vec![]),
        Op::GeI => (33, vec![]),
        Op::LtR => (34, vec![]),
        Op::LeR => (35, vec![]),
        Op::GtR => (36, vec![]),
        Op::GeR => (37, vec![]),
        Op::Jump(v) => (38, vec![v]),
        Op::JumpIfFalse(v) => (39, vec![v]),
        Op::JumpIfTrue(v) => (40, vec![v]),
        Op::AndJump(v) => (41, vec![v]),
        Op::OrJump(v) => (42, vec![v]),
        Op::Call(v) => (43, vec![v]),
        Op::Native(v) => (44, vec![v]),
        Op::Pop => (45, vec![]),
        Op::Return => (46, vec![]),
        Op::ReturnValue => (47, vec![]),
        Op::New(v) => (48, vec![v]),
        Op::Field(v) => (49, vec![v as u32]),
        Op::SetField(v) => (50, vec![v as u32]),
        Op::FieldArray(v) => (51, vec![v as u32]),
        Op::SetFieldArray(v) => (52, vec![v as u32]),
        Op::CallMethod { slot, args } => (53, vec![slot as u32, args as u32]),
        Op::Number => (54, vec![]),
        Op::At(v) => (55, vec![v]),
        Op::Release => (56, vec![]),
        Op::TypeId => (57, vec![]),
        Op::Cast(v) => (58, vec![v]),
        Op::Execute => (59, vec![]),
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
        }
        w.u32(self.functions.len() as u32);
        for f in &self.functions {
            w.str(&f.name);
            w.tys(&f.params);
            w.ty(f.returns);
            w.tys(&f.locals);
            w.tys(&f.arrays);
            w.u32(f.code.len() as u32);
            f.code.iter().for_each(|o| op(&mut w, o));
            w.u32s(&f.lines);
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
        w.u32(self.init);
        w.0
    }

    /// What [`Program::write`] wrote; an error if it isn't one, or is of
    /// another version, or doesn't hold together.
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
            p.natives.push(Native { name: r.str()?, params: r.tys()?, returns: r.ty()? });
        }
        for _ in 0..r.u32()? {
            p.globals.push(Global { name: r.str()?, ty: r.ty()?, array: r.u8()? != 0 });
        }
        for _ in 0..r.u32()? {
            let (name, params, returns, locals, arrays) = (r.str()?, r.tys()?, r.ty()?, r.tys()?, r.tys()?);
            let code = (0..r.u32()?).map(|_| r.op()).collect::<Result<_, _>>()?;
            let lines = r.u32s()?;
            p.functions.push(Function { name, params, returns, locals, arrays, code, lines });
        }
        for _ in 0..r.u32()? {
            let name = r.str()?;
            let parent = r.u32()?.checked_sub(1);
            p.classes.push(Class { name, parent, family: r.u32()?, type_id: r.u32()? as i32, fields: r.tys()?, arrays: r.tys()?, methods: r.u32s()? });
        }
        p.families = r.u32()?;
        p.init = r.u32()?;
        check(&p)?;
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
            6 => Ty::Object,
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
    fn cmp(&mut self) -> Result<Cmp, String> {
        Ok(match self.u32()? {
            0 => Cmp::Int,
            1 => Cmp::Real,
            2 => Cmp::Bool,
            3 => Cmp::Str,
            4 => Cmp::Handle,
            5 => Cmp::Code,
            6 => Cmp::Object,
            c => return Err(format!("a comparison {c}")),
        })
    }
    fn op(&mut self) -> Result<Op, String> {
        let n = self.u8()?;
        let mut a = || self.u32();
        Ok(match n {
            0 => Op::Int(a()? as i32),
            1 => Op::Real(a()?),
            2 => Op::Bool(a()? != 0),
            3 => Op::Str(a()?),
            4 => {
                let t = self.u32()?;
                Op::Zero(R(&[t as u8]).ty()?)
            }
            5 => Op::Code(a()?),
            6 => Op::Local(a()? as u16),
            7 => Op::SetLocal(a()? as u16),
            8 => Op::Global(a()?),
            9 => Op::SetGlobal(a()?),
            10 => Op::LocalArray(a()? as u16),
            11 => Op::SetLocalArray(a()? as u16),
            12 => Op::GlobalArray(a()?),
            13 => Op::SetGlobalArray(a()?),
            14 => Op::I2R,
            15 => Op::AddI,
            16 => Op::AddR,
            17 => Op::Concat,
            18 => Op::SubI,
            19 => Op::SubR,
            20 => Op::MulI,
            21 => Op::MulR,
            22 => Op::DivI,
            23 => Op::DivR,
            24 => Op::ModI,
            25 => Op::NegI,
            26 => Op::NegR,
            27 => Op::Not,
            28 => Op::Eq(self.cmp()?),
            29 => Op::Ne(self.cmp()?),
            30 => Op::LtI,
            31 => Op::LeI,
            32 => Op::GtI,
            33 => Op::GeI,
            34 => Op::LtR,
            35 => Op::LeR,
            36 => Op::GtR,
            37 => Op::GeR,
            38 => Op::Jump(a()?),
            39 => Op::JumpIfFalse(a()?),
            40 => Op::JumpIfTrue(a()?),
            41 => Op::AndJump(a()?),
            42 => Op::OrJump(a()?),
            43 => Op::Call(a()?),
            44 => Op::Native(a()?),
            45 => Op::Pop,
            46 => Op::Return,
            47 => Op::ReturnValue,
            48 => Op::New(a()?),
            49 => Op::Field(a()? as u16),
            50 => Op::SetField(a()? as u16),
            51 => Op::FieldArray(a()? as u16),
            52 => Op::SetFieldArray(a()? as u16),
            53 => {
                let slot = self.u32()? as u16;
                Op::CallMethod { slot, args: self.u32()? as u8 }
            }
            54 => Op::Number,
            55 => Op::At(a()?),
            56 => Op::Release,
            57 => Op::TypeId,
            58 => Op::Cast(a()?),
            59 => Op::Execute,
            n => return Err(format!("an operation {n}")),
        })
    }
}

/// What a program read must hold to be run: every index in its range
/// (a jump within its function, a call of a function there ...).
fn check(p: &Program) -> Result<(), String> {
    let (nf, nn, ng, ns, nc) = (p.functions.len() as u32, p.natives.len() as u32, p.globals.len() as u32, p.strings.len() as u32, p.classes.len() as u32);
    if p.init >= nf {
        return Err("no function setting the globals".into());
    }
    for c in &p.classes {
        if c.parent.is_some_and(|x| x >= nc) || c.family >= p.families || c.methods.iter().any(|&m| m >= nf) {
            return Err(format!("class {} names what isn't there", c.name));
        }
    }
    for f in &p.functions {
        let bad = |what: &str| Err(format!("{}: {what} that isn't there", f.name));
        if f.lines.len() != f.code.len() || f.locals.len() < f.params.len() {
            return bad("a part");
        }
        let n = f.code.len() as u32;
        for o in &f.code {
            let ok = match *o {
                Op::Str(i) => i < ns,
                Op::Code(i) | Op::Call(i) => i < nf,
                Op::Native(i) => i < nn,
                Op::Local(i) | Op::SetLocal(i) => (i as usize) < f.locals.len(),
                Op::LocalArray(i) | Op::SetLocalArray(i) => (i as usize) < f.arrays.len(),
                Op::Global(i) | Op::SetGlobal(i) | Op::GlobalArray(i) | Op::SetGlobalArray(i) => i < ng,
                Op::Jump(i) | Op::JumpIfFalse(i) | Op::JumpIfTrue(i) | Op::AndJump(i) | Op::OrJump(i) => i <= n,
                Op::New(i) | Op::Cast(i) => i < nc,
                Op::At(i) => i < p.families,
                _ => true,
            };
            if !ok {
                return bad(&format!("{o:?}"));
            }
        }
    }
    Ok(())
}
