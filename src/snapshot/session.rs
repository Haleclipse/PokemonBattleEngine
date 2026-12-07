//! A session snapshot's body, and `SessionSnapshot`'s JSON.

use serde::{Deserialize, Serialize};

use crate::engine::BattleSnapshot;
use crate::session::{RegisteredTeam, SessionPhase, SessionSnapshot, TeamSlot};
use crate::state::BattleRng;

use super::battle::{BattleBody, BattleBodyRef};
use super::envelope::SESSION;
use super::error::SnapshotError;
use super::{envelope, wire};

#[derive(Serialize)]
struct SessionBodyRef<'a> {
    pub(super) fingerprint: &'a str,
    #[serde(with = "wire")]
    pub(super) phase: SessionPhase,
    pub(super) registered: &'a [Option<RegisteredTeam>; 2],
    #[serde(serialize_with = "wire::serialize_ref")]
    pub(super) choices: &'a [Option<Vec<TeamSlot>>; 2],
    pub(super) sheets_accepted: [bool; 2],
    pub(super) rng: &'a BattleRng,
    pub(super) battle: Option<BattleBodyRef<'a>>,
}

#[derive(Deserialize)]
struct SessionBody {
    pub(super) fingerprint: String,
    #[serde(with = "wire")]
    pub(super) phase: SessionPhase,
    pub(super) registered: [Option<RegisteredTeam>; 2],
    #[serde(with = "wire")]
    pub(super) choices: [Option<Vec<TeamSlot>>; 2],
    pub(super) sheets_accepted: [bool; 2],
    pub(super) rng: BattleRng,
    pub(super) battle: Option<BattleBody>,
}

/// Snapshots as JSON (DESIGN.md §48.2). The JSON holds both sides' teams and the battle's
/// hidden information: a server keeps it to itself and sends players their views.
impl SessionSnapshot {
    /// The snapshot as one line of JSON, for storage.
    pub fn to_json(&self) -> String {
        envelope::write(SESSION, self.body(), false)
    }

    /// The snapshot as indented JSON, for reading and diffing.
    pub fn to_json_pretty(&self) -> String {
        envelope::write(SESSION, self.body(), true)
    }

    /// A snapshot back from `to_json` / `to_json_pretty` of an engine of the same layout
    /// version. `BattleSession::restore` checks it belongs to the format's registration.
    /// Trusted data: a text the engine never wrote is not guarded against beyond being read
    /// as JSON of the snapshot's shape.
    pub fn from_json(json: &str) -> Result<Self, SnapshotError> {
        let body: SessionBody = envelope::read(SESSION, json)?;
        Ok(Self {
            fingerprint: body.fingerprint,
            phase: body.phase,
            registered: body.registered,
            choices: body.choices,
            sheets_accepted: body.sheets_accepted,
            rng: body.rng,
            battle: body.battle.map(BattleSnapshot::from),
        })
    }

    fn body(&self) -> SessionBodyRef<'_> {
        SessionBodyRef {
            fingerprint: &self.fingerprint,
            phase: self.phase,
            registered: &self.registered,
            choices: &self.choices,
            sheets_accepted: self.sheets_accepted,
            rng: &self.rng,
            battle: self.battle.as_ref().map(BattleBodyRef::from),
        }
    }
}
