//! A VM for JASS, apart from any game: a program's bytecode ([`vm`]),
//! compiled from the game's JASS ([`compile`]); wc3-build compiles vJASS
//! and Zinc into the same bytecode. The game is reached through
//! [`vm::Host`] (wc3-run's is Game.dll's). See the README.

pub mod compile;
pub mod format;
pub mod vm;

#[cfg(test)]
mod tests;
