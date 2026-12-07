//! Where an event came from as an observer sees it: the caller of a move, an ability or item
//! named where the battle has shown it.

use crate::engine::{EffectSource, TraceEvent};
use crate::events::battle_event::Cause;
use crate::ids::{AbilityId, ItemId, PokemonId};
use crate::state::{CallSource, Disclosure};
use crate::view::Eye;

use super::renderer::Renderer;

impl Renderer<'_> {
    /// What called a move (`[from]`): the caller is its user's.
    pub(super) fn call(
        &self,
        eye: Eye,
        user: PokemonId,
        call: CallSource,
        event: &TraceEvent,
    ) -> Option<Cause> {
        let source = match call {
            CallSource::Move(move_id) => EffectSource::Move {
                pokemon: user,
                move_id,
            },
            CallSource::Ability(ability) => EffectSource::Ability {
                pokemon: user,
                ability,
            },
        };
        self.cause(eye, source, event)
    }

    /// What `source` shows `eye` of where an event came from: an ability or an item named where
    /// the eye knows the side, the event shows it or the battle has (its disclosures, §47.0
    /// item 12); nothing for the rules' own.
    pub(super) fn cause(
        &self,
        eye: Eye,
        source: EffectSource,
        event: &TraceEvent,
    ) -> Option<Cause> {
        Some(match source {
            EffectSource::Ability { pokemon, ability } => {
                if !self.knows(eye, pokemon) && !self.ability_shown(eye, pokemon, ability, event) {
                    return None;
                }
                Cause::Ability {
                    pokemon: self.id(eye, pokemon),
                    ability,
                }
            }
            EffectSource::Item { pokemon, item } => {
                if !self.knows(eye, pokemon) && !self.item_shown(eye, pokemon, item, event) {
                    return None;
                }
                Cause::Item {
                    pokemon: self.id(eye, pokemon),
                    item,
                }
            }
            EffectSource::Move { pokemon, move_id } => Cause::Move {
                user: self.id(eye, pokemon),
                move_id,
            },
            EffectSource::Status(status) => Cause::Status(status),
            EffectSource::Volatile(kind) => Cause::Volatile(kind),
            EffectSource::SideCondition(kind) => Cause::SideCondition(kind),
            EffectSource::Weather(weather) => Cause::Weather(weather),
            EffectSource::Terrain(terrain) => Cause::Terrain(terrain),
            EffectSource::Rule => return None,
        })
    }

    fn ability_shown(
        &self,
        eye: Eye,
        pokemon: PokemonId,
        ability: AbilityId,
        event: &TraceEvent,
    ) -> bool {
        let disclosed = event.disclosures().into_iter().flatten().any(|disclosure| {
            matches!(disclosure, Disclosure::AbilityShown(shown, named)
                if shown == pokemon && named == ability)
        });
        disclosed
            || self
                .state
                .knowledge
                .revealed(self.shown_id(eye, pokemon))
                .ability()
                == Some(ability)
    }

    fn item_shown(&self, eye: Eye, pokemon: PokemonId, item: ItemId, event: &TraceEvent) -> bool {
        let disclosed = event.disclosures().into_iter().flatten().any(|disclosure| {
            matches!(disclosure, Disclosure::ItemShown(shown, named) | Disclosure::ItemActed(shown, named)
                if shown == pokemon && named == item)
        });
        disclosed
            || self
                .state
                .knowledge
                .revealed(self.shown_id(eye, pokemon))
                .item()
                == Some(Some(item))
    }
}
