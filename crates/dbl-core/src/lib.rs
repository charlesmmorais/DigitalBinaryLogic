//! Engine of Digital Binary Logic: a binary sibling of Digital Ternary
//! Logic, itself a port of Sebastian Lague's Digital Logic Sim. NAND is the
//! only logic gate.
//!
//! - [`bits`]: pin states and the NAND gate.
//! - [`description`]: the JSON file format for chips and projects.
//! - [`builtins`]: the built-in chips and pin layout rules.
//! - [`library`]: looking chips up by name.
//! - [`sim`]: the simulator (chips compiled to a flat netlist).
//! - [`project`]: projects on disk.
//! - [`netlist`]: the `.dbl` text format.
//! - [`analysis`]: truth tables and test runs.
//! - [`verify`]: checking a chip against a rule for every input.
#![warn(missing_docs)]

pub mod analysis;
pub mod bits;
pub mod builtins;
pub mod chip_type;
pub mod description;
pub mod library;
pub mod netlist;
pub mod project;
pub mod sim;
pub mod verify;

pub use bits::PinState;
pub use chip_type::ChipType;
pub use description::*;
pub use library::ChipLibrary;
pub use sim::Simulator;
