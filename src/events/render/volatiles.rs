//! A volatile's start as its generation shows it, and how long the observers see it last.

use crate::events::battle_event::{BattleEvent, Lasts};
use crate::ids::PokemonId;
use crate::state::VolatileConditionKind;
use crate::view::Eye;

use super::renderer::Renderer;

impl Renderer<'_> {
    pub(super) fn volatile_started(
        &self,
        eye: Eye,
        pokemon: PokemonId,
        kind: VolatileConditionKind,
    ) -> Option<BattleEvent> {
        let lasts = if self.knows(eye, pokemon) {
            Lasts::UntilEnded
        } else if self.volatile_unseen(kind) {
            return None;
        } else {
            self.lasts(kind)
        };
        Some(BattleEvent::VolatileStarted {
            pokemon: self.id(eye, pokemon),
            kind,
            lasts,
        })
    }

    /// Whether the observers see nothing of `kind` start (the battle's counters and locks, a
    /// generation's silent ones).
    fn volatile_unseen(&self, kind: VolatileConditionKind) -> bool {
        self.rules
            .conditions
            .volatile_visibility
            .unseen
            .contains(kind)
    }

    /// How long the observers see `kind` last, by its generation's lines.
    fn lasts(&self, kind: VolatileConditionKind) -> Lasts {
        let visibility = &self.rules.conditions.volatile_visibility;
        if visibility.until_it_acts.contains(kind) {
            Lasts::UntilItActs
        } else if visibility.for_the_turn.contains(kind) {
            Lasts::ForTheTurn
        } else if visibility.ending_unseen.contains(kind) {
            Lasts::UntilItLeaves
        } else {
            Lasts::UntilEnded
        }
    }
}
