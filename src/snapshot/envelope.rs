//! The JSON envelope every snapshot is written in: its format, version and kind, then the body.

use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};

use super::error::SnapshotError;

pub(super) const FORMAT: &str = "pokemon-battle-engine-snapshot";

/// The layout's version: one more at every change of what a snapshot serializes to. The
/// fixtures under `tests/fixtures/snapshots/` read back byte for byte only under their version,
/// so a change of layout fails them until this moves.
pub(crate) const VERSION: u32 = 3;

pub(super) const BATTLE: &str = "battle";
pub(super) const SESSION: &str = "session";

#[derive(Serialize)]
struct Envelope<B> {
    pub(super) format: &'static str,
    pub(super) version: u32,
    pub(super) engine: &'static str,
    pub(super) kind: &'static str,
    pub(super) body: B,
}

/// The envelope without its body, read first: its fields decide the error before the body is.
#[derive(Deserialize)]
struct Header {
    pub(super) format: Option<String>,
    pub(super) version: Option<u32>,
    pub(super) kind: Option<String>,
    #[allow(dead_code)]
    pub(super) body: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct Body<B> {
    pub(super) body: B,
}

pub(super) fn write<B: Serialize>(kind: &'static str, body: B, pretty: bool) -> String {
    let envelope = Envelope {
        format: FORMAT,
        version: VERSION,
        engine: env!("CARGO_PKG_VERSION"),
        kind,
        body,
    };
    let json = if pretty {
        serde_json::to_string_pretty(&envelope)
    } else {
        serde_json::to_string(&envelope)
    };
    // Only maps with non-string keys or a failing `Serialize` impl can fail, and a snapshot
    // has neither.
    json.expect("a snapshot serializes")
}

pub(super) fn read<B: DeserializeOwned>(
    kind: &'static str,
    json: &str,
) -> Result<B, SnapshotError> {
    let json_error = |error: serde_json::Error| SnapshotError::Json(error.to_string());
    let header: Header = serde_json::from_str(json).map_err(json_error)?;
    if header.format.as_deref() != Some(FORMAT) {
        return Err(SnapshotError::NotASnapshot);
    }
    let found = header.version.ok_or(SnapshotError::NotASnapshot)?;
    if found != VERSION {
        return Err(SnapshotError::UnsupportedVersion {
            found,
            supported: VERSION,
        });
    }
    let found = header.kind.ok_or(SnapshotError::NotASnapshot)?;
    if found != kind {
        return Err(SnapshotError::WrongKind {
            expected: kind,
            found,
        });
    }
    serde_json::from_str::<Body<B>>(json)
        .map(|body| body.body)
        .map_err(json_error)
}
