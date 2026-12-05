//! A VM for JASS, apart from any game: a program's register bytecode
//! ([`vm`]), as bytes ([`format`]), verified before it's run ([`verify`]);
//! wc3-build compiles JASS, vJASS and Zinc to it. The game is reached through
//! [`vm::Host`] (wc3-run's is Game.dll's). See the README.

pub mod format;
pub mod verify;
pub mod vm;

#[cfg(test)]
mod tests;
