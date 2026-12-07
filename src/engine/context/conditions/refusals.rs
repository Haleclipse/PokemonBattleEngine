//! Who keeps a volatile off a Pokémon (an ability, its side's veil) and the line it says.

use crate::engine::context::battle_context::BattleContext;
use crate::engine::context::effect_source::EffectSource;
use crate::engine::trace::TraceEvent;
use crate::ids::{AbilityId, PokemonId};
use crate::state::VolatileConditionKind;

impl BattleContext<'_> {
    /// Showdown `TryAddVolatile`: an ability refuses the volatile — the target's own (Inner
    /// Focus: flinch; Purifying Salt, Insomnia, Vital Spirit: Yawn; Own Tempo: confusion; Leaf
    /// Guard: Yawn in sun; and, a step earlier in `runStatusImmunity`, Oblivious: infatuation)
    /// or, through `onAllyTryAddVolatile`, one on its side, its own included (Sweet Veil, Flower
    /// Veil, Aroma Veil).
    pub(in crate::engine::context) fn ability_blocks_volatile(
        &self,
        target: PokemonId,
        kind: VolatileConditionKind,
    ) -> bool {
        self.volatile_refuser(target, kind).is_some()
    }

    /// `ability_blocks_volatile`'s refusal with the Pokémon whose ability it is (an ally's for
    /// `onAllyTryAddVolatile`), whether its line names it — an `onImmunity` (Oblivious's
    /// infatuation) does not: `runStatusImmunity`'s `-immune|target` — and whether it is such an
    /// ally guard (the target's own Aroma Veil among them).
    fn volatile_refuser(
        &self,
        target: PokemonId,
        kind: VolatileConditionKind,
    ) -> Option<(PokemonId, AbilityId, bool, bool)> {
        use crate::effects::abilities::{VolatileGuard, VolatileGuardWhen};
        let pokemon = self.state.pokemon(target)?;
        let own = crate::engine::ability_handlers(self.state, self.rules, pokemon);
        let covers = |guard: &VolatileGuard| {
            guard.kinds.contains(&kind)
                && match guard.when {
                    VolatileGuardWhen::Always => true,
                    VolatileGuardWhen::Sun => {
                        crate::engine::weather_for(self.state, self.rules, target)
                            == Some(crate::state::WeatherKind::Sun)
                    }
                    VolatileGuardWhen::GrassType => {
                        crate::engine::types_of(self.state, self.rules, pokemon)
                            .contains(crate::dex::PokemonType::Grass)
                    }
                }
        };
        let refused = |named| Some((target, crate::engine::raw_ability(pokemon), named, false));
        if own.blocks_volatiles.contains(&kind)
            || own
                .in_forme_blocks
                .is_some_and(|guard| guard.volatiles.contains(&kind) && guard.holds(pokemon))
            || own.volatile_guard.is_some_and(|g| !g.allies && covers(&g))
        {
            return refused(true);
        }
        if own.status_immunity == Some(crate::effects::abilities::StatusImmunity::Volatile(kind)) {
            return refused(false);
        }
        // `runEvent`'s `speedSort`: of two guards on the side (an Aroma Veil Entrainment gave the
        // target beside its partner's own), the faster holder's refuses and is named (R-M10-53).
        crate::engine::allied_ability_holders(self.state, self.rules, target)
            .into_iter()
            .filter(|(_, b)| b.volatile_guard.is_some_and(|g| g.allies && covers(&g)))
            .min_by_key(|(holder, _)| {
                std::cmp::Reverse(crate::engine::stats::handler_speed(self.state, *holder))
            })
            .and_then(|(holder, _)| {
                self.state
                    .pokemon(holder)
                    .map(|ally| (holder, crate::engine::raw_ability(ally), true, true))
            })
    }

    /// A status move's volatile an ability refused (`ConditionApplyError::Immune`): the refusal's
    /// line names it — `-immune|target|[from] ability: Insomnia` for Yawn, `-block|target|ability:
    /// Aroma Veil|[of] holder` for a move's Taunt, Encore, Disable, Heal Block, Attract, Torment
    /// (R-M10-40). Whether it said anything: a refusal that did not (Gen 3-5 Oblivious's
    /// Attract, `onImmunity`) leaves the move's own `-fail` (R-M11-294).
    pub fn announce_volatile_refusal(
        &mut self,
        target: PokemonId,
        kind: VolatileConditionKind,
    ) -> bool {
        if let Some((holder, ability, true, _)) = self.volatile_refuser(target, kind) {
            self.volatile_blocked_by(target, kind, holder, ability);
            return true;
        }
        false
    }

    /// `holder`'s `ability` refusing `target` the volatile `kind`, saying so (`-immune|target|[from]
    /// ability: X`, or a veil's `-block|target|ability: X|[of] holder`; R-M11-297).
    pub(super) fn volatile_blocked_by(
        &mut self,
        target: PokemonId,
        kind: VolatileConditionKind,
        holder: PokemonId,
        ability: AbilityId,
    ) {
        self.trace.push(TraceEvent::VolatileBlocked {
            target,
            kind,
            by: EffectSource::Ability {
                pokemon: holder,
                ability,
            },
        });
    }

    /// A move's secondary volatile an ability refused (Psychic Noise's Heal Block): an
    /// `onAllyTryAddVolatile` guard names itself for a move's effect as for a status move's
    /// (Aroma Veil's `-block|target|ability: Aroma Veil|[of] holder`, R-M10-59); the target's own
    /// refusal of a secondary (Inner Focus's flinch, Own Tempo's confusion) says nothing.
    pub fn announce_secondary_volatile_refusal(
        &mut self,
        target: PokemonId,
        kind: VolatileConditionKind,
    ) {
        if let Some((holder, ability, true, true)) = self.volatile_refuser(target, kind) {
            self.volatile_blocked_by(target, kind, holder, ability);
        }
    }
}
