//! `BattleContext`: the one mutation-oriented context the state-changing effects are handed.

use crate::engine::mutation::{StatChangeCause, StatChangeRequest};
use crate::engine::trace::{BattleTrace, TraceEvent};
use crate::ids::{MoveId, PokemonId};
use crate::rules::{Fraction, ResolvedRules};
use crate::state::{BattleState, RandomRequestKind, Stat};

use super::effect_source::EffectSource;

/// The only mutation-oriented context exposed to state-changing effects.
///
/// Read-only modifier phases use narrower contexts below so an ability that merely modifies base
/// power cannot directly change HP or arbitrary battle state.
pub struct BattleContext<'a> {
    pub(super) state: &'a mut BattleState,
    pub(super) rules: &'a ResolvedRules,
    pub(super) trace: &'a mut BattleTrace,
    /// The dex, where the caller has it (a custom primary): what a move does to the Pokémon
    /// using it (a semi-invulnerable charge).
    pub(super) dex: Option<&'a crate::dex::ResolvedDex>,
    /// A move's stat changes under way as one `boost()` (`try_change_stat_stages`): its target,
    /// its source and the stages it began with, which cap each of its changes (R-M11-208).
    pub(super) boost_batch: Option<(PokemonId, EffectSource, crate::state::StatStages)>,
    /// Mist has said it refused a drop of the batch under way (one `-activate` for a `boost()`).
    pub(super) mist_shown: bool,
    /// The refusal that has spoken for the batch under way (Clear Body's `-fail|p|unboost`, once
    /// for a `boost()`).
    pub(super) refusal_shown: Option<(PokemonId, crate::engine::StatChangeBlockReason)>,
    /// A custom primary's failure that its own line has said (`BattleContext::fail_quietly`).
    pub(super) failure_said: bool,
}

impl<'a> BattleContext<'a> {
    /// Gen 1 Metronome and Mirror Move (`CallRules::caller_selects_the_called_move`): the
    /// move called becomes the side's last selected move (R-M8-72).
    pub fn select_the_called_move(&mut self, user: PokemonId, move_id: crate::ids::MoveId) {
        if !self.rules.conditions.calls.caller_selects_the_called_move {
            return;
        }
        if let Some(side) = self.state.pokemon(user).map(|pokemon| pokemon.side) {
            self.state.side_mut(side).last_selected_move =
                Some(crate::state::SelectedMove::Move(move_id));
        }
    }

    pub(crate) fn new(
        state: &'a mut BattleState,
        rules: &'a ResolvedRules,
        trace: &'a mut BattleTrace,
    ) -> Self {
        Self {
            state,
            rules,
            trace,
            dex: None,
            boost_batch: None,
            mist_shown: false,
            refusal_shown: None,
            failure_said: false,
        }
    }

    /// A custom primary about to fail whose own line said why (a refusal's `-immune` or
    /// `-block`, `cant|p|nopp|move`, `-boost|p|def|0` …): Showdown's `null`, so the move writes
    /// no `-fail` of its own (R-M11-294).
    pub fn fail_quietly(&mut self) {
        self.failure_said = true;
    }

    /// Whether the primary that ran failed quietly (`fail_quietly`).
    pub(crate) fn failure_said(&self) -> bool {
        self.failure_said
    }

    /// Pushes a trace event (an effect that records something of its own, §42.8).
    pub fn trace(&mut self, event: TraceEvent) {
        self.trace.push(event);
    }

    pub(crate) fn with_dex(mut self, dex: &'a crate::dex::ResolvedDex) -> Self {
        self.dex = Some(dex);
        self
    }

    /// Intrepid Sword / Dauntless Shield (`swordBoost` / `shieldBoost`): whether the entry
    /// boost to `stat` is due — always, or from Gen 9 only the first time this battle
    /// (`ConditionRules::entry_boost_once_per_battle`), which it then records.
    pub fn first_entry_boost(&mut self, pokemon: PokemonId, stat: Stat) -> bool {
        let once = self.rules.conditions.entry_boost_once_per_battle;
        let Some(holder) = self.state.pokemon_mut(pokemon) else {
            return false;
        };
        let given = match stat {
            Stat::Attack => &mut holder.history.sword_boost,
            _ => &mut holder.history.shield_boost,
        };
        if once && *given {
            return false;
        }
        *given = true;
        true
    }

    /// Supersweet Syrup (`syrupTriggered`): whether it has yet to act this battle, which it
    /// then records.
    pub fn first_syrup(&mut self, pokemon: PokemonId) -> bool {
        let Some(holder) = self.state.pokemon_mut(pokemon) else {
            return false;
        };
        !std::mem::replace(&mut holder.history.syrup_triggered, true)
    }

    pub fn item_state_mut(&mut self, pokemon: PokemonId) -> Option<&mut crate::state::ItemState> {
        self.state
            .pokemon_mut(pokemon)
            .map(|pokemon| &mut pokemon.item_state)
    }

    /// `pokemon`'s ability's state (Showdown `abilityState`).
    pub fn ability_state_mut(
        &mut self,
        pokemon: PokemonId,
    ) -> Option<&mut crate::state::AbilityState> {
        self.state
            .pokemon_mut(pokemon)
            .map(|pokemon| &mut pokemon.ability_state)
    }

    /// Order Up (DESIGN.md §43.4): the user of a commanded Dondozo raises one stat by the
    /// forme of the Tatsugiri it holds — Attack for a Curly one, Defense for a Droopy,
    /// Speed for a Stretchy.
    pub fn order_up(&mut self, user: PokemonId) {
        if !self.has_volatile(user, crate::state::VolatileConditionKind::Commanded) {
            return;
        }
        let Some(source) = self.adjacent_allies(user).into_iter().next() else {
            return;
        };
        let Some(forme) = self
            .state
            .pokemon(source)
            .and_then(|tatsugiri| tatsugiri.species.zip(crate::engine::species_of(tatsugiri)))
        else {
            return;
        };
        let stat = match forme.1 {
            crate::ids::SpeciesId::TATSUGIRI_DROOPY => crate::state::Stat::Defense,
            crate::ids::SpeciesId::TATSUGIRI_STRETCHY => crate::state::Stat::Speed,
            _ => crate::state::Stat::Attack,
        };
        self.try_change_stat_stage(StatChangeRequest {
            target: user,
            stat,
            stages: 1,
            source: EffectSource::Move {
                pokemon: user,
                move_id: MoveId::ORDER_UP,
            },
            cause: StatChangeCause::Move,
        });
    }

    /// Commander: the Tatsugiri takes the `commanding` volatile (DESIGN.md §43.4).
    pub fn start_commanding(&mut self, holder: PokemonId) -> bool {
        let started = self
            .state
            .pokemon_mut(holder)
            .is_some_and(|pokemon| pokemon.volatiles.set_commanding());
        if started {
            self.trace.push(TraceEvent::VolatileStarted {
                target: holder,
                kind: crate::state::VolatileConditionKind::Commanding,
            });
        }
        started
    }

    /// Commander: the Dondozo takes `commanded` — its `onStart` raises its five stats by two
    /// (`this.boost({atk: 2, spa: 2, spe: 2, def: 2, spd: 2})`).
    pub fn start_commanded(&mut self, holder: PokemonId) -> bool {
        let started = self
            .state
            .pokemon_mut(holder)
            .is_some_and(|pokemon| pokemon.volatiles.set_commanded());
        if !started {
            return false;
        }
        self.trace.push(TraceEvent::VolatileStarted {
            target: holder,
            kind: crate::state::VolatileConditionKind::Commanded,
        });
        for stat in [
            crate::state::Stat::Attack,
            crate::state::Stat::SpecialAttack,
            crate::state::Stat::Speed,
            crate::state::Stat::Defense,
            crate::state::Stat::SpecialDefense,
        ] {
            self.try_change_stat_stage(StatChangeRequest {
                target: holder,
                stat,
                stages: 2,
                source: EffectSource::Volatile(crate::state::VolatileConditionKind::Commanded),
                cause: StatChangeCause::Ability,
            });
        }
        true
    }

    /// Zen Mode's volatile goes on (`addVolatile('zenmode')`).
    pub fn set_zen_mode(&mut self, pokemon: PokemonId) -> bool {
        let started = self
            .state
            .pokemon_mut(pokemon)
            .is_some_and(|pokemon| pokemon.volatiles.set_zen_mode());
        if started {
            self.trace.push(TraceEvent::VolatileStarted {
                target: pokemon,
                kind: crate::state::VolatileConditionKind::ZenMode,
            });
        }
        started
    }

    /// Disguise / Ice Face: the holder's forme has been broken (`AbilityState::busted`).
    pub fn busted(&self, holder: PokemonId) -> bool {
        self.state
            .pokemon(holder)
            .is_some_and(|pokemon| pokemon.ability_state.busted)
    }

    /// Gen 7 Disguise takes a hit of `user`'s Rollout / Ice Ball chain (issues.md I212).
    pub fn delay_rolling(&mut self, user: PokemonId, move_id: crate::ids::MoveId) {
        if let Some(pokemon) = self.state.pokemon_mut(user) {
            pokemon.volatiles.delay_rolling(move_id);
        }
    }

    pub fn set_busted(&mut self, holder: PokemonId, busted: bool) {
        if let Some(pokemon) = self.state.pokemon_mut(holder) {
            pokemon.ability_state.busted = busted;
        }
    }

    /// Battle Bond: it has raised its holder already this battle.
    pub fn bond_triggered(&self, holder: PokemonId) -> bool {
        self.state
            .pokemon(holder)
            .is_some_and(|pokemon| pokemon.bond_triggered)
    }

    pub fn mark_bond_triggered(&mut self, holder: PokemonId) {
        if let Some(pokemon) = self.state.pokemon_mut(holder) {
            pokemon.bond_triggered = true;
        }
    }

    /// Zero to Hero: its Hero forme has announced itself since it changed.
    pub fn hero_announced(&self, holder: PokemonId) -> bool {
        self.state
            .pokemon(holder)
            .is_some_and(|pokemon| pokemon.hero_message_displayed)
    }

    pub fn mark_hero_announced(&mut self, holder: PokemonId) {
        if let Some(pokemon) = self.state.pokemon_mut(holder) {
            pokemon.hero_message_displayed = true;
        }
    }

    /// Embody Aspect: the Ogerpon `-Tera` forme has raised its stat this stint on the field
    /// (`abilityState.embodied`; the entry resets the ability state, DESIGN.md §44.6).
    pub fn embodied(&self, holder: PokemonId) -> bool {
        self.state
            .pokemon(holder)
            .is_some_and(|pokemon| pokemon.ability_state.embodied)
    }

    pub fn mark_embodied(&mut self, holder: PokemonId) {
        if let Some(pokemon) = self.state.pokemon_mut(holder) {
            pokemon.ability_state.embodied = true;
        }
    }

    /// Slow Start's `onStart`: its countdown starts at 5.
    pub fn start_slow_start(&mut self, holder: PokemonId) {
        if let Some(pokemon) = self.state.pokemon_mut(holder) {
            pokemon.ability_state.slow_start = 5;
        }
    }

    /// The Metronome item's `onStart`: the holder's `metronome` condition, counting from none
    /// (a holder that has one keeps its count).
    pub fn start_metronome(&mut self, holder: PokemonId) {
        if self
            .state
            .pokemon_mut(holder)
            .is_some_and(|pokemon| pokemon.volatiles.start_metronome())
        {
            self.trace.push(TraceEvent::VolatileStarted {
                target: holder,
                kind: crate::state::VolatileConditionKind::Metronome,
            });
        }
    }

    /// Slow Start's `onResidual`: one turn end off the countdown, if it still runs.
    pub fn tick_slow_start(&mut self, holder: PokemonId) {
        if let Some(pokemon) = self.state.pokemon_mut(holder) {
            pokemon.ability_state.slow_start = pokemon.ability_state.slow_start.saturating_sub(1);
        }
    }

    /// Showdown `sample(items)` over `len` items: the index drawn (`Sample`), nothing drawn when
    /// there is one.
    pub fn sample_index(&mut self, len: usize) -> usize {
        usize::from(self.state.rng.range_inclusive_for(
            RandomRequestKind::Sample,
            0,
            len.saturating_sub(1).min(usize::from(u16::MAX)) as u16,
        ))
    }

    /// A typed yes / no decision for an effect (Static's 30 %, Shed Skin's 33 %).
    pub fn chance(&mut self, kind: RandomRequestKind, fraction: Fraction) -> bool {
        self.state
            .rng
            .roll_ratio_for(kind, fraction.numerator, fraction.denominator)
    }

    pub fn shed_skin_checked(&mut self, holder: PokemonId, triggered: bool) {
        self.trace
            .push(TraceEvent::ShedSkinChecked { holder, triggered });
    }
}
