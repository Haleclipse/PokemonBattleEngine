//! A battle snapshot's body, and `BattleSnapshot`'s JSON.

use serde::{Deserialize, Serialize};

use crate::engine::{BattleSnapshot, PendingExecution};
use crate::state::BattleState;

use super::envelope;
use super::envelope::BATTLE;
use super::error::SnapshotError;

#[derive(Serialize)]
pub(super) struct BattleBodyRef<'a> {
    pub(super) rules_fingerprint: &'a str,
    pub(super) dex_fingerprint: &'a str,
    pub(super) state: &'a BattleState,
    pub(super) pending: &'a PendingExecution,
    pub(super) event_seq: u32,
}

impl<'a> From<&'a BattleSnapshot> for BattleBodyRef<'a> {
    fn from(snapshot: &'a BattleSnapshot) -> Self {
        Self {
            rules_fingerprint: &snapshot.rules_fingerprint,
            dex_fingerprint: &snapshot.dex_fingerprint,
            state: &snapshot.state,
            pending: &snapshot.pending,
            event_seq: snapshot.event_seq,
        }
    }
}

#[derive(Deserialize)]
pub(super) struct BattleBody {
    pub(super) rules_fingerprint: String,
    pub(super) dex_fingerprint: String,
    pub(super) state: BattleState,
    pub(super) pending: PendingExecution,
    pub(super) event_seq: u32,
}

impl From<BattleBody> for BattleSnapshot {
    fn from(body: BattleBody) -> Self {
        Self {
            state: body.state,
            pending: body.pending,
            rules_fingerprint: body.rules_fingerprint,
            dex_fingerprint: body.dex_fingerprint,
            event_seq: body.event_seq,
        }
    }
}

/// Snapshots as JSON (DESIGN.md §48.2). The JSON holds both sides' hidden information: a
/// server keeps it to itself and sends players their views.
impl BattleSnapshot {
    /// The snapshot as one line of JSON, for storage.
    pub fn to_json(&self) -> String {
        envelope::write(BATTLE, BattleBodyRef::from(self), false)
    }

    /// The snapshot as indented JSON, for reading and diffing.
    pub fn to_json_pretty(&self) -> String {
        envelope::write(BATTLE, BattleBodyRef::from(self), true)
    }

    /// A snapshot back from `to_json` / `to_json_pretty` of an engine of the same layout
    /// version. Restoring it (`rewind`, or a session's `restore`) checks it belongs to the
    /// battle's rules and dex. Trusted data: a text the engine never wrote is not guarded
    /// against beyond being read as JSON of the snapshot's shape.
    pub fn from_json(json: &str) -> Result<Self, SnapshotError> {
        envelope::read::<BattleBody>(BATTLE, json).map(Self::from)
    }
}
