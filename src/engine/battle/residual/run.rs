//! The end-of-turn residual run: the handlers one by one in their order, each condition's own
//! handler (`residual_effects.rs`) run from here, the Emergency Exit checks after.

use crate::engine::battle::engine::BattleEngine;
use crate::engine::context::{BattleContext, EffectSource};
use crate::engine::trace::TraceEvent;
use crate::ids::{PokemonId, SideId};
use crate::rules::ResidualKind;
use crate::state::{BattlePhase, RandomRequestKind, VolatileConditionKind};

use super::order;
use super::order::ResidualHandler;

/// How a residual handler ran (Showdown `fieldEvent`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::engine::battle) enum ResidualRun {
    /// Its callback ran; the faints it caused are settled right after it.
    Ran,
    /// Its count ran out and its `end` ran instead: the faints it caused wait for the next
    /// handler's settling (or the residual's end).
    Ended,
}

impl BattleEngine {
    /// End-of-turn residual scheduler (ROADMAP §7.3): every residual instance on the field is
    /// collected with its generation order key, sorted (order, faster first, sub-order), and
    /// run in that order; instances tied on all three are shuffled (Showdown `speedSort`: one
    /// `SpeedTie` decision each, `residual_tie_groups`). An instance whose holder has left the
    /// field or fainted since collection is skipped, as Showdown skips handlers of fainted
    /// holders.
    ///
    /// Showdown's `residual` action starts with `updateSpeed`: every sort in it — the handlers
    /// here, the weather's `eachEvent` — reads the speeds of that moment (`residual_speeds`), so
    /// the Gen 4 Tailwind that ends first still doubles its side's place (R-M9-46).
    pub(in crate::engine::battle) fn run_end_turn_residual(&mut self) {
        self.residual_speeds = self
            .active_pokemon()
            .into_iter()
            .map(|id| {
                (
                    id,
                    crate::engine::residual_speed(&self.state, &self.rules, id),
                )
            })
            .collect();
        self.run_residual_handlers();
        self.residual_speeds.clear();
    }

    fn run_residual_handlers(&mut self) {
        self.set_phase(BattlePhase::EndTurn);
        self.state.turn_actions_done = true;

        // Gen 4 Tailwind counts down before anything else in the residual.
        if self.rules.conditions.tailwind_ticks_first {
            for side in [SideId::P1, SideId::P2] {
                if self.state.side_mut(side).conditions.tick_tailwind() {
                    self.trace.push(TraceEvent::SideConditionEnded {
                        side,
                        kind: crate::state::SideConditionKind::Tailwind,
                    });
                }
            }
        }
        // So do Gen 3-4 screens, Mist, Safeguard and Lucky Chant (`onSideResidualOrder` 1-6),
        // before the weather can decide the battle.
        if self.rules.conditions.side_protections.tick_first {
            for side in [SideId::P1, SideId::P2] {
                for kind in self.state.side_mut(side).conditions.tick_timed() {
                    self.trace
                        .push(TraceEvent::SideConditionEnded { side, kind });
                }
            }
        }

        // Showdown's `residual` action keeps every active Pokémon's HP for the Emergency Exit
        // check once the whole residual is over — `getUndynamaxedHP()`, the space the residual's
        // own check reads (DESIGN.md §44.5).
        let hp_before: Vec<(PokemonId, u16)> = self
            .active_pokemon()
            .into_iter()
            .filter_map(|id| self.state.pokemon(id).map(|p| (id, p.undynamaxed_hp(None))))
            .collect();

        // Showdown's slot conditions run for a fainted occupant too (`isSlotCondition`): a Wish
        // whose slot has nobody standing counts down all the same, and heals no one if it runs
        // out there.
        self.tick_unattended_wishes();
        self.tick_unattended_future_attacks();
        let collected = self.collect_residuals();
        // Gen 2+: the duration-only handlers take their place among the others (§31.1).
        let positioned = self.rules.residual.durations.is_some();
        let durations = self.collect_durations();
        let mut tie_breaks = vec![0; collected.len() + durations.len()];
        for (index, _) in order::residual_tie_groups(&collected, &durations) {
            tie_breaks[index] = self.state.rng.next_u64_for(RandomRequestKind::SpeedTie);
        }
        let mut handlers: Vec<(ResidualHandler, u64)> = collected
            .into_iter()
            .map(ResidualHandler::Instance)
            .chain(durations.into_iter().map(ResidualHandler::Duration))
            .zip(tie_breaks)
            .collect();
        // A stable sort: handlers equal on every key keep their collection order.
        handlers.sort_by_key(|(handler, tie_break)| {
            let (order, speed, sub_order, slot) = handler.key();
            (
                // Showdown `comparePriority`: order, then speed, then sub-order — so in Gen 3-4
                // (everything at order 10) the faster Pokémon finishes all its residuals first.
                order,
                std::cmp::Reverse(speed),
                sub_order,
                std::cmp::Reverse(*tie_break),
                slot,
            )
        });

        // A handler whose count ran out (Showdown `fieldEvent` calls its `end` and moves on
        // without `faintMessages()`) leaves its faint to the next handler that runs: Perish Song
        // taking both last Pokémon in one residual is a draw, and a duration that goes on after
        // it (a terrain, a charge) settles those faints before the later ones count down.
        let mut faints_waiting = false;
        for (handler, _) in handlers {
            // Showdown `fieldEvent`: `faintMessages()` after every handler, and the residual
            // stops the moment the battle is decided.
            if self.state.outcome.is_some() {
                break;
            }
            let instance = match handler {
                ResidualHandler::Duration(duration) => {
                    match self.run_duration(duration.handler) {
                        None | Some(ResidualRun::Ended) => {}
                        Some(ResidualRun::Ran) => {
                            self.resolve_faints();
                            faints_waiting = false;
                        }
                    }
                    continue;
                }
                ResidualHandler::Instance(instance) => instance,
            };
            let Some(holder) = instance.holder else {
                // The field's residual: the weather (its tick, then its chip on everyone).
                if self.state.field.weather.is_some() {
                    self.run_weather_residual();
                    self.resolve_faints();
                    faints_waiting = false;
                }
                continue;
            };
            // Showdown `fieldEvent`: the handlers of a Pokémon that has fainted are skipped, and
            // so is one whose condition a prior handler removed (a Healer's cure ending
            // Nightmare).
            let on_field = self
                .state
                .active_position(holder, &self.rules.topology)
                .is_some();
            // A slot condition whose holder has fallen since collection still counts down,
            // striking or healing no one (its `onEnd` asks for a standing target).
            if let Some((side, slot)) = instance.position
                && (!on_field || self.state.pokemon(holder).is_some_and(|p| p.is_fainted()))
            {
                self.count_down_slot_condition(instance.kind, side, slot);
                self.resolve_faints();
                faints_waiting = false;
                continue;
            }
            if !on_field || !self.residual_condition_held(holder, instance.kind) {
                continue;
            }
            // One whose faint is still waiting is not yet `fainted`: its handler runs (to no
            // effect at 0 HP) and the faints settle after it — unless its count runs out, which
            // leaves them waiting (the Roost of a Pokémon Perish Song took, R-M10-66).
            if self
                .state
                .pokemon(holder)
                .is_some_and(|pokemon| pokemon.is_fainted())
            {
                if self.count_runs_out(holder, instance.kind) {
                    faints_waiting = true;
                } else {
                    self.resolve_faints();
                    faints_waiting = false;
                }
                continue;
            }
            let counted_out = self.count_runs_out(holder, instance.kind);
            self.trace.push(TraceEvent::ResidualEffect {
                holder,
                kind: instance.kind,
                order: instance.order,
                sub_order: instance.sub_order,
            });
            if self.run_residual(holder, instance.kind) == ResidualRun::Ended || counted_out {
                faints_waiting = true;
            } else {
                self.resolve_faints();
                faints_waiting = false;
            }
        }
        // Showdown's `upkeep`, the residual over unless it decided the battle — before the faints
        // a count that ran out left waiting (R-M11-83).
        if self.state.outcome.is_none() {
            self.trace.push(TraceEvent::Upkeep);
        }
        // No handler ran after that count (Showdown's next `faintMessages`). Gen 1, whose
        // durations are not handlers of the residual, ticks every duration-only effect before
        // those faints settle.
        let durations_ticked = faints_waiting && !positioned;
        if faints_waiting {
            if !positioned {
                self.expire_conditions_end_turn(false);
            }
            self.resolve_faints();
        }

        // Status counters advance once per turn, after the ticks; the turn's declared moves are
        // all spent. Time on the field (`active_turns`) advances when the next turn starts
        // (`BattleEngine::next_turn`), as Showdown's `activeTurns` does.
        let active = self.active_pokemon();
        for pokemon_id in active {
            if let Some(pokemon) = self.state.pokemon_mut(pokemon_id)
                && let Some(status) = &mut pokemon.status
            {
                status.advance_turn();
            }
        }
        self.state.pending_movers.clear();
        self.state.struggling.clear();

        // The durations (Tailwind 26, Trick Room / terrain 27, and every duration-only effect
        // after them) tick inside Showdown's residual, after every handler that can knock a
        // Pokémon out: a battle decided in the residual never gets there.
        if self.state.outcome.is_some() {
            return;
        }
        if !durations_ticked {
            self.expire_conditions_end_turn(positioned);
        }
        // Its Emergency Exit checks wait for the `Update` after it (`residual_emergency_exits`).
        self.residual_hp_before = hp_before;
    }

    /// The residual's Emergency Exit checks (Showdown's Gen 5+ `residualPokemon` loop), after the
    /// drags, the faints and the `Update` that follow the residual: a berry eaten there can lift
    /// a holder back over half its HP (R-M11-213).
    pub(in crate::engine::battle) fn residual_emergency_exits(&mut self) {
        let hp_before = std::mem::take(&mut self.residual_hp_before);
        let mut ctx = BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
        let mut exited = false;
        for (pokemon, before) in hp_before {
            // The residual's own check reads through `getUndynamaxedHP` (DESIGN.md §44.5).
            exited |= ctx.emergency_exit_residual(pokemon, before);
        }
        // Showdown runs this `EmergencyExit` after the residual's `checkFainted`, whose switch
        // flags on the fainted the exit clears: their slots are asked for after the exit's. One
        // a hit in the residual already ordered out (a Future Sight setting off Wimp Out) clears
        // nothing (`target.switchFlag` returns first): one request for all (R-M8-130).
        self.state.faint_refills_held = exited;
    }

    /// A Wish's or a foreseen attack's count on `side`'s `slot`, its holder down: one residual
    /// off, gone at the last without its effect.
    fn count_down_slot_condition(&mut self, kind: ResidualKind, side: SideId, slot: usize) {
        let side = self.state.side_mut(side);
        match kind {
            ResidualKind::Wish => {
                if let Some(index) = side.wishes.iter().position(|wish| wish.slot == slot) {
                    let wish = &mut side.wishes[index];
                    wish.turns_remaining = wish.turns_remaining.saturating_sub(1);
                    if wish.turns_remaining == 0 {
                        side.wishes.remove(index);
                    }
                }
            }
            _ => {
                if let Some(index) = side.future_attacks.iter().position(|a| a.slot == slot) {
                    let attack = &mut side.future_attacks[index];
                    attack.turns_remaining = attack.turns_remaining.saturating_sub(1);
                    if attack.turns_remaining == 0 {
                        side.future_attacks.remove(index);
                    }
                }
            }
        }
    }

    /// Runs one residual handler; `Ended` when its count ran out (Showdown's `handler.end`).
    pub(in crate::engine::battle) fn run_residual(
        &mut self,
        holder: PokemonId,
        kind: ResidualKind,
    ) -> ResidualRun {
        match kind {
            // Dynamax's `onResidual`: one turn older; the third turn's end is the `endTurn`
            // sweep (`expire_dynamax`, after the whole residual).
            ResidualKind::DynamaxCounter => {
                if let Some(pokemon) = self.state.pokemon_mut(holder) {
                    pokemon.volatiles.count_a_dynamax_turn();
                }
                return ResidualRun::Ran;
            }
            ResidualKind::Wish => self.run_wish(holder),
            ResidualKind::FutureAttack => return self.run_future_attack(holder),
            ResidualKind::PerishSong => return self.run_perish_song(holder),
            // Field-scoped; dispatched from `run_end_turn_residual` without a holder.
            ResidualKind::Weather => {}
            // A berry at the end of the turn: its own `onResidual` (Gen 2-3 HP and confusion
            // berries, Gen 2 Berry Juice), or a Gen 2 status berry's check.
            ResidualKind::Berry => {
                let Some((_, item)) = crate::engine::held_item(&self.state, &self.rules, holder)
                else {
                    return ResidualRun::Ran;
                };
                let mut ctx = BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
                match item.residual {
                    Some(participant) if participant.kind == kind => {
                        (participant.handler)(&mut ctx, holder);
                    }
                    Some(_) => {}
                    None => ctx.feed_turn_end_berry(holder),
                }
            }
            // Item residuals: the holder's item, if it still has the one that was scheduled.
            ResidualKind::Leftovers
            | ResidualKind::BlackSludge
            | ResidualKind::StatusOrb
            | ResidualKind::MicleBerry
            | ResidualKind::WhiteHerb
            | ResidualKind::MirrorHerb
            | ResidualKind::EjectPack
            | ResidualKind::StickyBarb => {
                let Some((_, item)) = crate::engine::held_item(&self.state, &self.rules, holder)
                else {
                    return ResidualRun::Ran;
                };
                if let Some(participant) = item.residual
                    && participant.kind == kind
                {
                    let mut ctx = BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
                    (participant.handler)(&mut ctx, holder);
                }
            }
            // Ability residuals (Shed Skin, Speed Boost, Slow Start, Gen 3 Truant, Rain Dish,
            // Hydration, Healer, Bad Dreams, Moody, Harvest, Cud Chew, Pickup); Harvest asks the dex whether
            // the last item is a berry.
            ResidualKind::ShedSkin
            | ResidualKind::SpeedBoost
            | ResidualKind::SlowStart
            | ResidualKind::Truant
            | ResidualKind::RainDish
            | ResidualKind::Hydration
            | ResidualKind::Healer
            | ResidualKind::BadDreams
            | ResidualKind::Moody
            | ResidualKind::Harvest
            | ResidualKind::CudChew
            | ResidualKind::Pickup
            | ResidualKind::FormeChange
            | ResidualKind::Opportunist => {
                let Some(ability) = self
                    .state
                    .pokemon(holder)
                    .and_then(|p| crate::engine::ability_running(&self.state, &self.rules, p))
                else {
                    return ResidualRun::Ran;
                };
                if let Some(participant) =
                    crate::engine::ability_behavior(&self.rules, ability).residual
                    && participant.kind == kind
                {
                    let mut ctx = BattleContext::new(&mut self.state, &self.rules, &mut self.trace)
                        .with_dex(&self.dex);
                    (participant.handler)(&mut ctx, holder);
                }
            }
            ResidualKind::LeechSeed => self.run_leech_seed(holder),
            ResidualKind::Rampage => return self.run_rampage_residual(holder),
            ResidualKind::Uproar => return self.run_uproar(holder),
            ResidualKind::FreezeThaw => self.run_freeze_thaw(holder),
            ResidualKind::Ingrain | ResidualKind::AquaRing => {
                let Some(max_hp) = self.state.pokemon(holder).map(|p| p.base_max_hp()) else {
                    return ResidualRun::Ran;
                };
                let volatile = if kind == ResidualKind::Ingrain {
                    VolatileConditionKind::Ingrain
                } else {
                    VolatileConditionKind::AquaRing
                };
                let mut ctx = BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
                let amount = ctx.big_root(holder, (max_hp / 16).max(1));
                ctx.apply_heal(crate::engine::HealRequest {
                    target: holder,
                    amount,
                    source: EffectSource::Volatile(volatile),
                    direct: false,
                });
            }
            ResidualKind::PartiallyTrapped => self.run_partially_trapped(holder),
            ResidualKind::FirePledge => {
                let Some(pokemon) = self.state.pokemon(holder) else {
                    return ResidualRun::Ran;
                };
                // Fire types are spared (Showdown's `onResidual`: `!pokemon.hasType('Fire')`).
                if crate::engine::types_of(&self.state, &self.rules, pokemon)
                    .contains(crate::dex::PokemonType::Fire)
                {
                    return ResidualRun::Ran;
                }
                let amount = (pokemon.base_max_hp() / 8).max(1);
                let mut ctx = BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
                ctx.apply_damage(crate::engine::DamageRequest {
                    target: holder,
                    amount: crate::engine::DamageAmount(amount),
                    kind: crate::engine::DamageKind::Residual,
                    source: EffectSource::SideCondition(
                        crate::state::SideConditionKind::FirePledge,
                    ),
                    flags: crate::engine::DamageFlags::default(),
                });
            }
            ResidualKind::Octolock => {
                BattleContext::new(&mut self.state, &self.rules, &mut self.trace)
                    .octolock_residual(holder);
            }
            ResidualKind::GrassyTerrain => {
                let Some(pokemon) = self.state.pokemon(holder) else {
                    return ResidualRun::Ran;
                };
                if !crate::engine::environment::grounded(&self.state, &self.rules, pokemon)
                    || crate::engine::two_turn::hiding(pokemon).is_some()
                {
                    return ResidualRun::Ran;
                }
                let amount = (pokemon.base_max_hp() / 16).max(1);
                let mut ctx = BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
                ctx.apply_heal(crate::engine::HealRequest {
                    target: holder,
                    amount,
                    source: EffectSource::Terrain(crate::state::TerrainKind::Grassy),
                    direct: false,
                });
            }
            ResidualKind::Poison | ResidualKind::Toxic | ResidualKind::Burn => {
                self.run_status_residual(holder);
            }
            ResidualKind::Taunt => self.tick_volatile(holder, VolatileConditionKind::Taunt),
            ResidualKind::Encore => {
                // Showdown: `duration--` first (ending at 0), then `onResidual` ends it early
                // when the encored move has no PP left.
                self.tick_volatile(holder, VolatileConditionKind::Encore);
                let out_of_pp = self.state.pokemon(holder).is_some_and(|pokemon| {
                    pokemon.volatiles.encored_move().is_some_and(|encored| {
                        pokemon
                            .move_slot_of(encored)
                            .is_none_or(|slot| slot.pp == 0)
                    })
                });
                if out_of_pp
                    && let Some(pokemon) = self.state.pokemon_mut(holder)
                    && pokemon.volatiles.remove(VolatileConditionKind::Encore)
                {
                    self.trace.push(TraceEvent::VolatileEnded {
                        target: holder,
                        kind: VolatileConditionKind::Encore,
                        seen: true,
                    });
                }
            }
            ResidualKind::Disable => self.tick_volatile(holder, VolatileConditionKind::Disable),
            ResidualKind::Nightmare => self.run_nightmare(holder),
            ResidualKind::Curse => self.run_curse(holder),
            ResidualKind::Yawn => self.run_yawn(holder),
            ResidualKind::HealBlock => {
                self.tick_volatile(holder, VolatileConditionKind::HealBlock);
            }
            ResidualKind::Embargo => self.tick_volatile(holder, VolatileConditionKind::Embargo),
            ResidualKind::MagnetRise => {
                self.tick_volatile(holder, VolatileConditionKind::MagnetRise)
            }
            ResidualKind::Telekinesis => {
                self.tick_volatile(holder, VolatileConditionKind::Telekinesis)
            }
            ResidualKind::SaltCure => self.run_salt_cure(holder),
            ResidualKind::SyrupBomb => self.run_syrup_bomb(holder),
            ResidualKind::ThroatChop => {
                self.tick_volatile(holder, VolatileConditionKind::ThroatChop);
            }
            ResidualKind::LaserFocus => {
                self.tick_volatile(holder, VolatileConditionKind::LaserFocus);
            }
            // `-singleturn`'s, ended with no line: the observers see them gone as the turn ends —
            // not where the battle ends in it (R-M10-44's countdown, R-M11-38).
            ResidualKind::Roost | ResidualKind::Electrify | ResidualKind::Powder => {
                let kind = match kind {
                    ResidualKind::Roost => VolatileConditionKind::Roost,
                    ResidualKind::Electrify => VolatileConditionKind::Electrify,
                    _ => VolatileConditionKind::Powder,
                };
                BattleContext::new(&mut self.state, &self.rules, &mut self.trace)
                    .end_volatile_unseen(holder, kind);
            }
            ResidualKind::MicleBoost => {
                self.tick_volatile(holder, VolatileConditionKind::MicleBerry);
            }
        }
        ResidualRun::Ran
    }
}
