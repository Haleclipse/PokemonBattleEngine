//! `FieldView`: the field as an observer sees it.

use crate::state::{FieldConditionKind, TerrainKind, WeatherKind};

use super::battle::BattleView;

/// The field, as everyone sees it: public.
#[derive(Clone, Copy)]
pub struct FieldView<'a> {
    pub(super) view: BattleView<'a>,
}

impl<'a> FieldView<'a> {
    pub fn weather(&self) -> Option<WeatherKind> {
        self.view
            .engine
            .state()
            .field
            .weather
            .map(|weather| weather.kind)
    }

    pub fn terrain(&self) -> Option<TerrainKind> {
        self.view
            .engine
            .state()
            .field
            .terrain
            .map(|terrain| terrain.kind)
    }

    /// The conditions on the field (Trick Room, Gravity …): the announced ones. Echoed Voice's
    /// count Showdown keeps as one without a word (`echoedvoice`'s `onFieldStart`).
    pub fn conditions(&self) -> impl Iterator<Item = FieldConditionKind> + 'a {
        self.view
            .engine
            .state()
            .field
            .conditions()
            .iter()
            .map(|condition| condition.kind())
            .filter(|kind| *kind != FieldConditionKind::EchoedVoice)
    }
}
