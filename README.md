# jass-vm

A VM for Warcraft III's JASS: its bytecode, how it runs, how its state is
saved and loaded, and the program's file. wc3-run runs a map's script on it
instead of the game's VM (a map's `[features]` `jass=1`); wc3-build makes
the program of vJASS and Zinc (`wc3_build::bytecode`, the map's
`war3map.jvm`).

## Concept (decided 2026-12-05)

- **A runner of JASS knowing nothing of the game.** Values, operations,
  threads, objects, saving, the program's file are its; all the game is
  the host's (`Host`): natives by name, handles, waits, `ExecuteFunc`'s
  thread, the operations' limit, reals. wc3-run is the host in the game;
  the editor's debugging and tests without the game have hosts of their
  own.
- **The host schedules.** The VM runs a thread till it ends or waits;
  which thread runs when (waits, timers, callbacks) is the host's: in
  wc3-run the game's, so events come in the game's order; a host
  without the game keeps its own queue of waits and timers.
- **One compiler, wc3-build's.** Strict JASS (a map's `war3map.j`, the
  game's `.ai`, compiled when they're loaded) and vJASS and Zinc (a map's
  `war3map.jvm`, compiled when it's built) go through wc3-build's IR to
  one code generator; jass-vm only runs (its `compile` goes).
- **Registers, not a stack.** Each function's values in numbered
  registers (its parameters, locals and temporaries), each operation
  naming its own: fewer operations than a stack's, and each register of
  one type, which the verifier checks.
- **A sandbox, verified when loaded.** A program from a map is a program
  off the internet: before it runs, every operation is checked (each
  register's type, every index in its range, each call's arguments, each
  jump inside its function); one that fails is refused with where and
  why, and the map runs on the game's VM. Running a program that passed
  never panics, and no value is ever of a kind other than its register's.
- **Version 0**: the format changes as it needs (maps are built again),
  a program of another version refused.

## Parts

- **`vm`**: values (integer, real as its bits, boolean, string, handle,
  code, object), the operations on registers (each function's: its
  parameters, its locals, then temporaries; a handle in a parameter or
  local is held, in a temporary not, as the game's registers aren't),
  threads (a stack of frames, each its registers; one waiting goes on
  where it stopped), and the host (the game: natives, handles held
  and let go, globals changed). Reals are the host's (`Reals`: the game's
  softfloat in wc3-run, IEEE in tests). Objects (vJASS's structs) are
  objects of their own: fields and field arrays, a class with its methods'
  table (`CallMethod` dispatched by the object), a number in their family
  (what they are as an integer; numbers given back given again, the last
  first). A field of a null object is a fault, as a variable read before
  it's set.
- **`vm::saved`**: a VM's state and its waiting threads as bytes and back:
  every global, array, family and object (each once, in a table, so an
  object held in several places, or in itself, comes back so).
- **`format`**: a program as bytes (`JVM\0`, a version, its parts), read
  back only of its own version and verified.
- **`verify`**: the verifier (see the concept): types of registers,
  fields, globals, arguments; indices; classes a tree, a child's fields
  and methods its parent's first and alike; no code running off its end.
  A save read back is checked as well (each value of its place's type,
  each object numbered as its family has it).

`cargo test` runs the VM on programs made by hand, and the verifier on
ones it refuses; JASS compiled and run is wc3-build's tests'.

Public domain (CC0-1.0).
