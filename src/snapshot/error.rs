//! `SnapshotError`: why a snapshot could not be read.

use std::fmt;

use super::envelope::FORMAT;

/// Why a JSON text is not a snapshot to read back (`BattleSnapshot::from_json`,
/// `SessionSnapshot::from_json`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SnapshotError {
    /// Not JSON, or not a snapshot body of this engine's layout: the parser's message, with
    /// its line and column.
    Json(String),
    /// JSON, but not a snapshot: no `"format": "pokemon-battle-engine-snapshot"`.
    NotASnapshot,
    /// A snapshot of another layout version: only the same version reads back.
    UnsupportedVersion { found: u32, supported: u32 },
    /// A snapshot of the other kind: a session's read as a battle's, or a battle's as a
    /// session's.
    WrongKind {
        expected: &'static str,
        found: String,
    },
}

impl fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(message) => write!(f, "not a snapshot's JSON: {message}"),
            Self::NotASnapshot => write!(f, "not a {FORMAT}"),
            Self::UnsupportedVersion { found, supported } => write!(
                f,
                "a snapshot of layout version {found}; this engine reads version {supported}"
            ),
            Self::WrongKind { expected, found } => {
                write!(
                    f,
                    "a {found} snapshot where a {expected} snapshot was expected"
                )
            }
        }
    }
}

impl std::error::Error for SnapshotError {}
