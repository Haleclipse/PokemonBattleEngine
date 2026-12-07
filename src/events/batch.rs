//! A batch of events to send, as one observer sees them, and its JSON (DESIGN.md §48.4.5, E6): an
//! envelope naming the format and its layout's version around the batch, the events through the
//! private `Wire` (§48.4.3 question 3), as snapshots are.
//!
//! ```json
//! {"format":"pokemon-battle-engine-events","version":1,"engine":"0.1.0","body":{"observer":…,"events":[…]}}
//! ```

use std::fmt;

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

use crate::view::Observer;

use super::battle_event::BattleEvent;
use super::record::EventRecord;

const FORMAT: &str = "pokemon-battle-engine-events";

/// The layout's version: one more at every change of what a batch serializes to. Only a batch of
/// the same version reads back, as for snapshots.
pub(crate) const VERSION: u32 = 1;

/// One event of a batch: its number and turn in the battle (`EventRecord::seq`, `turn`), and the
/// event as the batch's observer saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub struct SeenEvent {
    pub seq: u32,
    pub turn: u32,
    pub event: BattleEvent,
}

/// The events one observer is given of some records (`EventRecord::seen_by`), or all of them as
/// they are: what a server sends a player or a spectator, or keeps for itself. The omniscient
/// batch holds both sides' hidden information.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventBatch {
    observer: Option<Observer>,
    events: Vec<SeenEvent>,
}

impl EventBatch {
    /// What `observer` is given of `records`: the events it sees, in order.
    #[must_use]
    pub fn seen_by(records: &[EventRecord], observer: Observer) -> Self {
        Self {
            observer: Some(observer),
            events: records
                .iter()
                .filter_map(|record| {
                    record.seen_by(observer).map(|event| SeenEvent {
                        seq: record.seq(),
                        turn: record.turn(),
                        event: *event,
                    })
                })
                .collect(),
        }
    }

    /// All of `records`, as they are (`EventRecord::omniscient`).
    #[must_use]
    pub fn omniscient(records: &[EventRecord]) -> Self {
        Self {
            observer: None,
            events: records
                .iter()
                .map(|record| SeenEvent {
                    seq: record.seq(),
                    turn: record.turn(),
                    event: *record.omniscient(),
                })
                .collect(),
        }
    }

    /// Whose batch it is: `None` for the omniscient one.
    #[must_use]
    pub fn observer(&self) -> Option<Observer> {
        self.observer
    }

    /// The events, in order.
    #[must_use]
    pub fn events(&self) -> &[SeenEvent] {
        &self.events
    }

    /// The batch as JSON.
    #[must_use]
    pub fn to_json(&self) -> String {
        self.write(false)
    }

    /// The batch as indented JSON.
    #[must_use]
    pub fn to_json_pretty(&self) -> String {
        self.write(true)
    }

    /// The batch `to_json` wrote: of the same layout version only.
    pub fn from_json(json: &str) -> Result<Self, EventBatchError> {
        let json_error = |error: serde_json::Error| EventBatchError::Json(error.to_string());
        let header: Header = serde_json::from_str(json).map_err(json_error)?;
        if header.format.as_deref() != Some(FORMAT) {
            return Err(EventBatchError::NotAnEventBatch);
        }
        let found = header.version.ok_or(EventBatchError::NotAnEventBatch)?;
        if found != VERSION {
            return Err(EventBatchError::UnsupportedVersion {
                found,
                supported: VERSION,
            });
        }
        let body: Envelope<BatchBody> = serde_json::from_str(json).map_err(json_error)?;
        Ok(Self {
            observer: body.body.observer,
            events: body.body.events,
        })
    }

    fn write(&self, pretty: bool) -> String {
        let envelope = Envelope {
            format: FORMAT.to_owned(),
            version: VERSION,
            engine: env!("CARGO_PKG_VERSION").to_owned(),
            body: BatchBodyRef {
                observer: self.observer,
                events: &self.events,
            },
        };
        let json = if pretty {
            serde_json::to_string_pretty(&envelope)
        } else {
            serde_json::to_string(&envelope)
        };
        // Only maps with non-string keys or a failing `Serialize` impl can fail, and a batch has
        // neither.
        json.expect("an event batch serializes")
    }
}

/// Why a JSON text is not an event batch to read back (`EventBatch::from_json`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EventBatchError {
    /// Not JSON, or not a batch body of this engine's layout: the parser's message, with its line
    /// and column.
    Json(String),
    /// JSON, but not a batch: no `"format": "pokemon-battle-engine-events"`.
    NotAnEventBatch,
    /// A batch of another layout version: only the same version reads back.
    UnsupportedVersion { found: u32, supported: u32 },
}

impl fmt::Display for EventBatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(message) => write!(f, "not an event batch's JSON: {message}"),
            Self::NotAnEventBatch => write!(f, "not a {FORMAT}"),
            Self::UnsupportedVersion { found, supported } => write!(
                f,
                "an event batch of layout version {found}; this engine reads version {supported}"
            ),
        }
    }
}

impl std::error::Error for EventBatchError {}

#[derive(Serialize, Deserialize)]
struct Envelope<B> {
    format: String,
    version: u32,
    engine: String,
    body: B,
}

/// The envelope without its body, read first: its fields decide the error before the body is.
#[derive(Deserialize)]
struct Header {
    format: Option<String>,
    version: Option<u32>,
    #[allow(dead_code)]
    body: Option<IgnoredAny>,
}

#[derive(Serialize)]
struct BatchBodyRef<'a> {
    #[serde(with = "crate::snapshot::wire")]
    observer: Option<Observer>,
    #[serde(serialize_with = "crate::snapshot::wire::serialize_ref")]
    events: &'a Vec<SeenEvent>,
}

#[derive(Deserialize)]
struct BatchBody {
    #[serde(with = "crate::snapshot::wire")]
    observer: Option<Observer>,
    #[serde(with = "crate::snapshot::wire")]
    events: Vec<SeenEvent>,
}
