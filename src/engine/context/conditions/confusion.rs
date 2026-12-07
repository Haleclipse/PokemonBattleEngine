//! Confusion as it starts: a move's, a berry's, Berserk Gene's, and how long it lasts.

use crate::engine::context::battle_context::BattleContext;
use crate::engine::context::effect_source::EffectSource;
use crate::engine::context::error::ConditionApplyError;
use crate::engine::trace::TraceEvent;
use crate::ids::PokemonId;
use crate::state::{RandomRequestKind, TerrainKind, VolatileConditionKind};

/// How long a confusion lasts (Showdown `effectState.time`).
#[derive(Debug, Clone, Copy)]
enum ConfusionTime {
    /// Drawn between the two (`RandomRequestKind::Duration`).
    Drawn(u8, u8),
    /// Set, nothing drawn (Gen 2 Berserk Gene's 256).
    Fixed(u16),
}

impl BattleContext<'_> {
    /// Confusion lasts a generation-resolved random `time` (RandomRequestKind::Duration) and
    /// does not stack: an already confused target draws nothing (Showdown `addVolatile` fails
    /// before the `onStart` that rolls the time).
    pub fn try_set_confusion(
        &mut self,
        target: PokemonId,
        source: PokemonId,
    ) -> Result<(), ConditionApplyError> {
        let lifecycle = self.rules.status.lifecycle;
        self.try_set_confusion_lasting(
            target,
            source,
            (lifecycle.confusion_time_min, lifecycle.confusion_time_max),
        )
    }

    /// Gen 2 Berserk Gene at the top of the turn (`ItemBehavior::turn_start`; Showdown's
    /// `onUpdate`): the holder uses it up — its `boosts`, +2 Attack — and is confused by its own
    /// doing (`addVolatile('confusion')`, the event's target the source: Safeguard does not stop
    /// it).
    pub fn use_berserk_gene(&mut self, holder: PokemonId) {
        let item = crate::ids::ItemId::BERSERK_GENE;
        if self.consume_item(holder).is_none() {
            return;
        }
        self.try_change_stat_stage(crate::engine::StatChangeRequest {
            target: holder,
            stat: crate::state::Stat::Attack,
            stages: 2,
            source: EffectSource::Item {
                pokemon: holder,
                item,
            },
            cause: crate::engine::StatChangeCause::Item,
        });
        // Gen 2's `confusion.onStart`: `time = 256` from the gene, nothing drawn.
        let _ = self.start_confusion(holder, holder, ConfusionTime::Fixed(256));
    }

    /// The target's ability's `onHit` for a move whose `volatileStatus` is confusion (Own
    /// Tempo: `-immune|target|confusion`; the confusion was its `blocks_volatiles`).
    pub fn confusion_move_hit(&mut self, target: PokemonId) {
        if let Some(ability) = self.running_ability(target)
            && crate::engine::ability_behavior(self.rules, ability).announces_blocked_confusion
        {
            self.volatile_blocked_by(target, VolatileConditionKind::Confusion, target, ability);
        }
    }

    /// `try_set_confusion` for a status move's own confusion (Confuse Ray, Swagger): Safeguard
    /// refusing it says so (`-activate|p|move: Safeguard`, a move with no secondary effect;
    /// R-M11-284).
    pub fn try_set_confusion_by_status_move(
        &mut self,
        target: PokemonId,
        source: PokemonId,
    ) -> Result<(), ConditionApplyError> {
        let lifecycle = self.rules.status.lifecycle;
        let culprit =
            crate::engine::protections::Culprit::by_move(self.state, self.rules, source, target);
        self.start_confusion_by(
            target,
            source,
            culprit,
            ConfusionTime::Drawn(lifecycle.confusion_time_min, lifecycle.confusion_time_max),
            true,
        )
    }

    /// `try_set_confusion` with its `time` drawn from `time` (Gen 2 Thrash's fatigue: 2-3).
    pub fn try_set_confusion_lasting(
        &mut self,
        target: PokemonId,
        source: PokemonId,
        time: (u8, u8),
    ) -> Result<(), ConditionApplyError> {
        self.start_confusion(target, source, ConfusionTime::Drawn(time.0, time.1))
    }

    /// A confusion berry's confusion on the eater that dislikes its flavor (`onEat`), the eater
    /// its own source: Safeguard stands in the way only where `culprit` is someone else
    /// (`BerryRules::safeguard_stops_own_berry_confusion`, a berry flung at it).
    pub(in crate::engine::context) fn confuse_berry_eater(
        &mut self,
        eater: PokemonId,
        culprit: crate::engine::protections::Culprit,
    ) -> Result<(), ConditionApplyError> {
        let lifecycle = self.rules.status.lifecycle;
        let time = ConfusionTime::Drawn(lifecycle.confusion_time_min, lifecycle.confusion_time_max);
        self.start_confusion_by(eater, eater, culprit, time, false)
    }

    fn start_confusion(
        &mut self,
        target: PokemonId,
        source: PokemonId,
        time: ConfusionTime,
    ) -> Result<(), ConditionApplyError> {
        let culprit =
            crate::engine::protections::Culprit::by_move(self.state, self.rules, source, target);
        self.start_confusion_by(target, source, culprit, time, false)
    }

    fn start_confusion_by(
        &mut self,
        target: PokemonId,
        source: PokemonId,
        culprit: crate::engine::protections::Culprit,
        time: ConfusionTime,
        by_status_move: bool,
    ) -> Result<(), ConditionApplyError> {
        let Some(pokemon) = self.state.pokemon(target).filter(|p| !p.is_fainted()) else {
            return Err(ConditionApplyError::InvalidTarget);
        };
        if pokemon.volatiles.contains(VolatileConditionKind::Confusion) {
            return Err(ConditionApplyError::AlreadyActive);
        }
        // Own Tempo (`onTryAddVolatile`: `null`).
        if self.ability_blocks_volatile(target, VolatileConditionKind::Confusion) {
            return Err(ConditionApplyError::Immune);
        }
        // Misty Terrain (Gen 7+ `onTryAddVolatile`): no confusion for a grounded Pokémon that
        // is not semi-invulnerable.
        if self.rules.conditions.terrain.misty_blocks_confusion
            && self.state.field.terrain.map(|t| t.kind) == Some(TerrainKind::Misty)
            && self.terrain_covers(target)
        {
            // A status move's own: `-activate|p|move: Misty Terrain` (R-M11-286).
            if by_status_move {
                self.trace.push(TraceEvent::TerrainActivated {
                    pokemon: target,
                    terrain: TerrainKind::Misty,
                });
            }
            return Err(ConditionApplyError::Immune);
        }
        // Safeguard (`onTryAddVolatile`), before the duration is drawn: someone else's doing.
        if crate::engine::protections::safeguard_refuses(self.state, target, culprit) {
            if by_status_move {
                self.trace.push(TraceEvent::SideConditionActivated {
                    pokemon: target,
                    kind: crate::state::SideConditionKind::Safeguard,
                });
            }
            return Err(ConditionApplyError::Immune);
        }
        let time = match time {
            ConfusionTime::Drawn(min, max) => self.state.rng.range_inclusive_for(
                RandomRequestKind::Duration,
                u16::from(min),
                u16::from(max),
            ),
            ConfusionTime::Fixed(time) => time,
        };
        let pokemon = self
            .state
            .pokemon_mut(target)
            .ok_or(ConditionApplyError::InvalidTarget)?;
        if !pokemon.volatiles.set_confusion(source, time) {
            return Err(ConditionApplyError::AlreadyActive);
        }
        self.trace.push(TraceEvent::VolatileStarted {
            target,
            kind: VolatileConditionKind::Confusion,
        });
        // Gen 2: confused by another Pokémon's move, the target eats its confusion berry at
        // once (pokecrystal `BattleCommand_FinishConfusingTarget`, I33).
        self.status_inflicted(target, Some(source));
        Ok(())
    }
}
