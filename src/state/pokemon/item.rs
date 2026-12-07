//! A Pokémon's held item state.

use serde::{Deserialize, Serialize};

use super::stats::Stat;

/// Showdown `itemState`: what the Pokémon's held item keeps between events. Entering the field
/// starts it over (`switchIn`), and so does losing the item (`useItem`, `eatItem`:
/// `clearEffectState`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemState {
    /// Mirror Herb: the raises the holder's foes got, by stat in the order they first came
    /// (`boosts`); the herb is ready once it kept one (`ready`).
    #[serde(with = "crate::snapshot::wire")]
    pub kept_raises: Vec<(Stat, i8)>,
    /// Eject Pack: a stage of the holder's went down (`eject`).
    pub eject: bool,
    /// Booster Energy: its `onStart` ran since the holder came in (`started`); until then its
    /// `onUpdate` does nothing.
    pub started: bool,
}
