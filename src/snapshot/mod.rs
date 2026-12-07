//! Snapshots as JSON (DESIGN.md §48.2): an envelope naming the format, the layout's version, the
//! engine that wrote it and the kind of snapshot, around the snapshot's body.
//!
//! ```json
//! {"format":"pokemon-battle-engine-snapshot","version":3,"engine":"0.1.0","kind":"battle","body":{…}}
//! ```
//!
//! Only a snapshot of the same layout version reads back (§48.2.3 question 1): the engine
//! migrates none, as it promises no battle across versions either (crate docs, "Randomness and
//! reproducibility"). The body is the internal types' own serde layout; `u64` values are decimal
//! strings, beyond what a JavaScript number holds exactly. The state has no hashed container, so
//! one state writes one sequence of bytes.
//!
//! A snapshot is trusted data (§48.2.3 question 2): malformed JSON, another format, version or
//! kind is an error, and restoring checks the fingerprints and the battle's invariants; a body
//! edited into something the engine never wrote is not guarded against. It holds both sides'
//! hidden information.

mod battle;
mod codecs;
mod envelope;
mod error;
mod session;
pub(crate) mod wire;

pub(crate) use codecs::{arc_slice, option_arc, u64_string, u64_strings};
pub use error::SnapshotError;
