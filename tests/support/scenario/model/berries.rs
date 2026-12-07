//! The berries the oracle's log shows eaten or flung, and the confusion a berry gives.

use serde_json::Value;

use crate::support::Who;
use crate::support::scenario::log::who_from_text;
use crate::support::scenario::tapes::labelled_stat;

/// The berries whose eating cures a non-volatile status (`-curestatus` follows the `[eat]`):
/// Gen 3+ and Gen 2's.
pub(in crate::support::scenario) const STATUS_CURING_BERRIES: [&str; 12] = [
    "Cheri Berry",
    "Chesto Berry",
    "Pecha Berry",
    "Rawst Berry",
    "Aspear Berry",
    "Lum Berry",
    "PRZ Cure Berry",
    "PSN Cure Berry",
    "Burnt Berry",
    "Ice Berry",
    "Mint Berry",
    "Miracle Berry",
];

/// The berries that confuse a holder whose nature dislikes them.
pub(in crate::support::scenario) const CONFUSION_BERRIES: [&str; 5] = [
    "Figy Berry",
    "Wiki Berry",
    "Mago Berry",
    "Aguav Berry",
    "Iapapa Berry",
];

/// What eating a berry drew (DESIGN.md R145, R185).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BerryDraw {
    /// A confusion berry's confusion: its duration, read from the frames.
    Confusion,
    /// Starf Berry's stat: its place in `engine::STAGED_STATS`, which the draw names.
    Stat(u16),
}

impl BerryDraw {
    /// The stage change `event` right after `eaten` (a Pokémon and the berry it just ate, from
    /// `berry_eaten`): the berry's own (a pinch berry's `this.boost`) — and for Starf Berry the
    /// stat it drew.
    pub(in crate::support::scenario) fn berry_boost(
        eaten: Option<&(Who, String)>,
        event: &Value,
    ) -> Option<(Who, Option<Self>)> {
        let (eater, berry) = eaten?;
        if !matches!(event["kind"].as_str(), Some("boost" | "unboost"))
            || serde_json::from_value::<Who>(event["pokemon"].clone())
                .ok()
                .as_ref()
                != Some(eater)
        {
            return None;
        }
        let draw = (berry == "Starf Berry")
            .then(|| labelled_stat(&format!("boost:{}", event["stat"].as_str()?)))
            .flatten()
            .and_then(|stat| {
                pokemon_battle_engine::engine::STAGED_STATS
                    .iter()
                    .position(|staged| *staged == stat)
            })
            .map(|code| Self::Stat(code as u16));
        Some((eater.clone(), draw))
    }
}

/// A Fling's thrown berry (`events` after its `move`, up to the next action) and the Pokémon
/// it struck (`target`).
pub(in crate::support::scenario) fn flung(
    events: &[Value],
    target: &Value,
) -> Option<(Who, String)> {
    let target = serde_json::from_value::<Who>(target.clone()).ok()?;
    events
        .iter()
        .take_while(|event| !matches!(event["kind"].as_str(), Some("move" | "cant" | "turn")))
        .find_map(|event| {
            (event["kind"] == "enditem" && event["args"][2] == "[from] move: Fling")
                .then(|| event["args"][1].as_str())
                .flatten()
                .filter(|item| item.ends_with(" Berry"))
                .map(|berry| (target.clone(), berry.to_string()))
        })
}

/// `-enditem|p|X Berry|[eat]`, or a berry taken and eaten by another
/// (`-enditem|target|X Berry|[from] stealeat|[move] Bug Bite|[of] user`): the eater and the
/// berry.
pub(in crate::support::scenario) fn berry_eaten(event: &Value) -> Option<(Who, String)> {
    if event["kind"] != "enditem" {
        return None;
    }
    let eater = if event["args"][2] == "[eat]" {
        who_from_text(&event["args"][0])?
    } else if event["args"][2] == "[from] stealeat" {
        let user = event["args"][4].as_str()?.strip_prefix("[of] ")?;
        who_from_text(&Value::from(user))?
    } else {
        return None;
    };
    let berry = event["args"][1].as_str()?;
    Some((eater, berry.to_string()))
}

/// Where a berry drew a decision for a Pokémon outside any action (DESIGN.md R145).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::support::scenario) enum BerryConfusionAt {
    /// The switch-in of a Pokémon a switch brought in (hazards took its HP down).
    Entry,
    /// The `Update` right after the weather's residual (Gen 7+).
    AfterWeather,
    /// The residual's closing `Update`.
    ResidualEnd,
}

/// Every berry outside an action's that drew a decision: the event position of its
/// `-start|p|confusion` (a confusion berry) or `-boost` (Starf Berry), the eater, where, and
/// what it drew.
pub(in crate::support::scenario) fn outside_berry_confusions(
    events: &[Value],
    after_weather: bool,
) -> Vec<(usize, Who, BerryConfusionAt, BerryDraw)> {
    let mut out = Vec::new();
    let mut entrant: Option<Who> = None;
    let mut in_residual = false;
    let mut eaten: Option<(Who, usize)> = None;
    let mut just_eaten: Option<(Who, String)> = None;
    for (position, event) in events.iter().enumerate() {
        let previous = just_eaten.take();
        just_eaten = berry_eaten(event);
        let kind = event["kind"].as_str().unwrap_or("");
        match kind {
            "switch" => entrant = serde_json::from_value::<Who>(event["pokemon"].clone()).ok(),
            "move" | "cant" => entrant = None,
            "residual" => in_residual = true,
            "turn" => in_residual = false,
            _ => {}
        }
        // Starf Berry's boost follows its `-enditem` at once.
        let (eater, at, draw) =
            if let Some((eater, Some(draw))) = BerryDraw::berry_boost(previous.as_ref(), event) {
                (eater, position.saturating_sub(1), draw)
            } else {
                if let Some(eater) = confusion_berry_eaten(event) {
                    eaten = Some((eater, position));
                    continue;
                }
                let Some((eater, at)) = eaten.take() else {
                    continue;
                };
                if kind == "heal" {
                    eaten = Some((eater, at));
                    continue;
                }
                // A lock's fatigue right after a berry that did not confuse (Gen 3's Iapapa Berry
                // healing a Pokémon whose Outrage ends in the same residual) is not the berry's
                // (R-M8-79).
                if kind != "start"
                    || event["args"][1] != "confusion"
                    || event["args"]
                        .as_array()
                        .is_some_and(|args| args.iter().any(|arg| arg == "[fatigue]"))
                    || who_from_text(&event["args"][0]).as_ref() != Some(&eater)
                {
                    continue;
                }
                (eater, at, BerryDraw::Confusion)
            };
        let place = if in_residual {
            let weather = at.checked_sub(1).is_some_and(|before| {
                events[before]["from"]
                    .as_str()
                    .is_some_and(|from| from == "[from] Sandstorm" || from == "[from] Hail")
            });
            if after_weather && weather {
                BerryConfusionAt::AfterWeather
            } else {
                BerryConfusionAt::ResidualEnd
            }
        } else if entrant.is_some() {
            // At an entry: the entrant's berry (on the hazards), or another's its `Update` fed
            // with the entry (a Gen 4 pinch berry after a replacement came in, R-M8-107).
            BerryConfusionAt::Entry
        } else {
            continue;
        };
        out.push((position, eater, place, draw));
    }
    out
}

/// Whether `event` is a Pokémon eating a confusion berry; the Pokémon.
pub(in crate::support::scenario) fn confusion_berry_eaten(event: &Value) -> Option<Who> {
    berry_eaten(event)
        .filter(|(_, berry)| CONFUSION_BERRIES.contains(&berry.as_str()))
        .map(|(eater, _)| eater)
}
