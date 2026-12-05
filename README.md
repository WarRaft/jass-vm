# jass-vm

A VM for Warcraft III's JASS: its bytecode, how it runs, how its state is
saved and loaded, and the program's file. wc3-run runs a map's script on it
instead of the game's VM (a map's `[features]` `jass=1`); wc3-build makes
the program of vJASS and Zinc (`wc3_build::bytecode`, the map's
`war3map.jvm`).

- **`vm`**: values (integer, real as its bits, boolean, string, handle,
  code, object), the operations, threads (a stack of frames; one waiting
  goes on where it stopped), and the host (the game: natives, handles held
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
- **`compile`**: strict JASS (the game's `common.j`, `Blizzard.j`, a
  map's `war3map.j`, an `.ai`) compiled to bytecode, typed as the game's
  compiler types it.
- **`format`**: a program as bytes (`JVM\0`, a version, its parts), read
  back only of its own version and checked (every index in its range)
  before it's run.

`cargo test` runs the VM on scripts of its own; with the game's scripts
(`real_scripts_compile`) when they're there.

Public domain (CC0-1.0).
