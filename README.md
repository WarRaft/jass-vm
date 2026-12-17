# jass-vm

A VM for Warcraft III's JASS: bytecode, execution, saving and loading its
state, the program's file. wc3-run runs a map's script on it instead of
the game's VM (`[jass] vm`); wc3-build makes its programs
(`wc3_build::bytecode`, a map's `war3map.jvm`).

## At a glance

- **Code:** `src/vm.rs` (values, operations on registers, threads, the
  `Host`; `vm::saved`: state as bytes and back), `src/format.rs` (the
  program file: `JVM\0`, version, parts), `src/verify.rs` (the verifier),
  `src/tests.rs`.
- **Build / test:** `cargo test` runs the VM on hand-made programs and the
  verifier on ones it refuses; JASS compiled and run is in wc3-build's
  tests.
- **Related:** wc3-build (the one compiler), wc3-run (the host in the
  game). License CC0-1.0.

## Rules (decided 2026-12-05)

- **Knows nothing of the game.** Values, operations, threads, objects,
  saving and the file are the VM's; everything of the game is the host's
  (`Host`): natives by name, handles, waits, `ExecuteFunc`'s thread, the
  operation limit, reals (`Reals`: the game's softfloat in wc3-run, IEEE
  in tests). The editor's debugger and tests have hosts of their own.
- **The host schedules.** The VM runs a thread until it ends or waits;
  which thread runs when is the host's (wc3-run: the game's, so events
  come in the game's order; a host without the game keeps its own queue).
- **One compiler, wc3-build's.** Strict JASS (`war3map.j`, the game's
  `.ai`, compiled on load) and vJASS/Zinc (`war3map.jvm`, compiled on
  build) go through wc3-build's IR to one code generator; jass-vm only
  runs.
- **Registers, not a stack.** Each function's values in numbered registers
  (parameters, locals, temporaries), each of one type, which the verifier
  checks.
- **A sandbox, verified on load.** A map's program is a program off the
  internet: every operation is checked first (register types, every index
  in range, call arguments, jumps inside the function). One that fails is
  refused with where and why, and the map runs on the game's VM. A program
  that passed never panics and no value is ever of a kind other than its
  register's. A save read back is checked too.
- **Version 0:** the format changes as needed (maps are rebuilt); another
  version is refused.
- **Our own objects for our own rendering (decided 2026-12-11, planned).**
  New types for new mapmakers (text in the world, bolts, UI: inventories,
  windows), drawn by wc3-run's renderer. The game's types (`texttag`,
  `lightning` ...) and how they behave are never touched: compatibility.
  Ours don't extend `handle`: their ids are the VM's own pool, so making
  one never moves the game's handle count, and one may be made for one
  player alone (`if GetLocalPlayer() == p`: an inventory is each player's
  own; made for all and shown to some would be 12 copies or placing by
  `GetLocalPlayer`). The rule is the game's, the mapmaker's to keep:
  **nothing asynchronous may decide what's synchronous**. Nothing enforces
  it; their getters are tagged `@async` (the hover says their result may
  differ between players). Their natives are tagged `@vm` (jass-vm only:
  a build with `vm=0` that calls one is an error), declared and
  documented in our declarations (warraft.org's base), next to UjAPI's,
  which keep UjAPI's names and signatures.

## Reference

- **Values:** integer, real (as bits), boolean, string, handle, code,
  object. A handle in a parameter or local is held, in a temporary not
  (as the game's registers).
- **Threads:** a stack of frames, each its registers; a waiting one goes
  on where it stopped.
- **Objects** (vJASS structs): fields and field arrays; a class with its
  methods' table (`CallMethod` dispatched by the object); a number in its
  family (what it is as an integer; freed numbers reused, the last
  first). A null object's fields are instance 0's (vJASS's `S(0).next`,
  a list's head: element 0 of its arrays): one object per class
  declaring the field, by the register's type, so a parent's field is
  the same for its children; a method of a null object dispatched by its
  class is a fault, as is a variable read before it's set.
- **A debugger's** (format version 4): each function has its file (the
  build's name of it) and its variables' names; with `Vm::debug` on, the
  host's `Host::line` is told each statement (an op whose line isn't the
  last op's of its frame, or a jump back to one), and `Thread::frames`
  gives each frame's function, line and registers. Waiting there is the
  host's (wc3-run's `src/jass/debug.rs`).
- **The game's script** (`Program::script`): a map
  built `script=jvm` has no `war3map.j`; its program carries the
  declarations the game is given in its place (wc3-run hands them over as
  the map's `war3map.j`). Empty when the map has its own.
- **`vm::saved`:** every global, array, family and object, each once in a
  table, so shared or self-referencing objects come back so.
- **Verifier:** types of registers, fields, globals, arguments; indices;
  classes form a tree, a child's fields and methods its parent's first
  and alike; no code runs off its end.
