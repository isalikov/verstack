//! A client of language servers. It answers the questions of `language` with a server that speaks LSP.
//!
//! No type of LSP leaves this crate. JSON and the conversion of positions never run on the thread of the caller.

mod client;
mod environment;
mod find;
mod framing;
mod origin;
mod process;
mod server;
mod sync;

pub use environment::environment;
pub use process::Launcher;
pub use server::{Config, Program, Server, Timeouts, rust_analyzer};
