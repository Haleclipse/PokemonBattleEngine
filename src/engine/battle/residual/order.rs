//! The residual's order: each instance's key (order, speed, sub-order, slot), the speed the
//! schedules read, the speed ties Showdown's `speedSort` draws.

use crate::engine::battle::durations::DurationHandler;
use crate::engine::battle::engine::BattleEngine;
use crate::ids::{PokemonId, SideId};
use crate::rules::ResidualKind;
use crate::state::WeatherKind;

#[derive(Debug, Clone, Copy)]
pub(in crate::engine::battle) struct ResidualInstance {
    /// `None` for a field-scoped residual (the weather).
    pub(super) holder: Option<PokemonId>,
    pub(super) kind: ResidualKind,
    pub(super) order: u8,
    pub(super) sub_order: u8,
    pub(super) speed: u32,
    pub(super) slot: usize,
    /// A slot condition's place (Wish, Future Sight): it counts down there even once its holder
    /// has fainted (Showdown `fieldEvent` keeps a fainted holder's `isSlotCondition` handlers).
    pub(super) position: Option<(SideId, usize)>,
}

/// A handler of the residual: one with a callback, or one that only counts an effect down.
#[derive(Debug, Clone, Copy)]
pub(super) enum ResidualHandler {
    Instance(ResidualInstance),
    Duration(crate::engine::battle::durations::DurationInstance),
}

impl ResidualHandler {
    /// `(order, speed, sub-order, slot)`.
    pub(super) fn key(&self) -> (u8, u32, u8, usize) {
        match self {
            Self::Instance(instance) => (
                instance.order,
                instance.speed,
                instance.sub_order,
                instance.slot,
            ),
            Self::Duration(duration) => (
                duration.order,
                duration.speed,
                duration.sub_order,
                usize::MAX,
            ),
        }
    }
}

/// Showdown `speedSort` on the residual handlers: the ones equal in order, speed and sub-order
/// (the field's weather ties nothing) are shuffled — the duration-only ones too, among
/// themselves and with the others (two sides' Safeguards, a Pokémon's Protect counter and its
/// Endure). Returns (index, tie group) in collection order — the instances, then the durations
/// past them — the order their `SpeedTie` decisions are drawn.
pub(super) fn residual_tie_groups(
    instances: &[ResidualInstance],
    durations: &[crate::engine::battle::durations::DurationInstance],
) -> Vec<(usize, usize)> {
    let keys: Vec<Option<(u8, u32, u8)>> = instances
        .iter()
        .map(|instance| {
            instance
                .holder
                .map(|_| (instance.order, instance.speed, instance.sub_order))
        })
        .chain(
            durations
                .iter()
                .map(|duration| Some((duration.order, duration.speed, duration.sub_order))),
        )
        .collect();
    let mut groups: Vec<(u8, u32, u8)> = Vec::new();
    let mut tied = Vec::new();
    for (index, key) in keys.iter().enumerate() {
        let Some(key) = key else {
            continue;
        };
        if !keys
            .iter()
            .enumerate()
            .any(|(other, k)| other != index && k.as_ref() == Some(key))
        {
            continue;
        }
        let group = groups.iter().position(|g| g == key).unwrap_or_else(|| {
            groups.push(*key);
            groups.len() - 1
        });
        tied.push((index, group));
    }
    tied
}

/// Indices of equal values, each with its group (first-seen order).
fn tie_groups(speeds: &[u32]) -> Vec<(usize, usize)> {
    let mut groups: Vec<u32> = Vec::new();
    let mut tied = Vec::new();
    for (index, speed) in speeds.iter().enumerate() {
        if speeds.iter().filter(|s| *s == speed).count() < 2 {
            continue;
        }
        let group = groups.iter().position(|g| g == speed).unwrap_or_else(|| {
            groups.push(*speed);
            groups.len() - 1
        });
        tied.push((index, group));
    }
    tied
}

/// The end-of-turn speed ties a replay has to plan (`BattleEngine::pending_residual_ties`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResidualTies {
    /// Tied residual handlers (holder, kind, tie group), in the order their decisions are drawn.
    pub handlers: Vec<(PokemonId, crate::rules::ResidualKind, usize)>,
    /// Tied duration-only handlers (handler, tie group), drawn after `handlers`; a tie group may
    /// hold both kinds.
    pub durations: Vec<(DurationHandler, usize)>,
    /// Pokémon tied for the order the weather chips them (Pokémon, tie group), drawn after.
    pub weather: Vec<(PokemonId, usize)>,
}

impl BattleEngine {
    /// The speed the residual and weather schedules order by: Showdown's residual starts with
    /// `updateSpeed` and sorts its handlers once, so it is the effective speed (stages,
    /// paralysis, Tailwind, Choice Scarf; Gen 2-3's Quick Claw) of that moment, inverted under
    /// Trick Room — which is also what a replay previewing the residual's ties reads.
    pub(in crate::engine::battle) fn residual_speed(&self, pokemon: PokemonId) -> u32 {
        self.residual_speeds
            .iter()
            .find(|(id, _)| *id == pokemon)
            .map_or_else(
                || crate::engine::residual_speed(&self.state, &self.rules, pokemon),
                |(_, speed)| *speed,
            )
    }

    /// The active Pokémon (in `active_pokemon` order) whose Speed ties another's as the weather
    /// chips them, by index, each with its tie group.
    pub(in crate::engine::battle) fn weather_tie_groups(&self) -> Vec<(usize, usize)> {
        let speeds: Vec<u32> = self
            .active_pokemon()
            .into_iter()
            .map(|id| self.residual_speed(id))
            .collect();
        tie_groups(&speeds)
    }

    internal!(
        /// The end-of-turn decisions a replay has to plan before the residual runs (DESIGN.md
        /// §12.4): the residual handlers that tie, in the order their `SpeedTie` decisions are drawn
        /// with their tie groups, then — when the weather will chip this turn — the Pokémon that
        /// tie for its order.
        pub fn pending_residual_ties(&self) -> super::ResidualTies {
            let instances = self.collect_residuals();
            let durations = self.collect_durations();
            let tied = residual_tie_groups(&instances, &durations);
            let handlers = tied
                .iter()
                .filter_map(|&(index, group)| {
                    let instance = instances.get(index)?;
                    Some((instance.holder?, instance.kind, group))
                })
                .collect();
            let durations = tied
                .iter()
                .filter_map(|&(index, group)| {
                    Some((
                        durations.get(index.checked_sub(instances.len())?)?.handler,
                        group,
                    ))
                })
                .collect();
            let suppressed = crate::engine::weather::suppressed(&self.state, &self.rules);
            let chips = self.state.field.weather.is_some_and(|weather| {
                weather.turns_remaining != 1
                    && !suppressed
                    && match weather.kind {
                        WeatherKind::Sandstorm => true,
                        WeatherKind::Snow => self.rules.weather.hail_damages,
                        _ => false,
                    }
            });
            let active = self.active_pokemon();
            let weather = if chips {
                self.weather_tie_groups()
                    .into_iter()
                    .map(|(index, group)| (active[index], group))
                    .collect()
            } else {
                Vec::new()
            };
            super::ResidualTies {
                handlers,
                durations,
                weather,
            }
        }
    );

    pub(in crate::engine::battle) fn active_pokemon(&self) -> crate::rules::OnField {
        let mut active = crate::rules::OnField::new();
        for side in [SideId::P1, SideId::P2] {
            active.extend(self.state.side(side).active.iter().copied().flatten());
        }
        active
    }
}
