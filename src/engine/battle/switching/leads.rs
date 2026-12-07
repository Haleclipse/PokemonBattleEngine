//! The leads' switch-in at the start of the battle (Showdown `start`), and their speed ties.

use crate::engine::battle::engine::BattleEngine;
use crate::engine::context::{BattleContext, PendingFaints};
use crate::engine::execution::PendingExecution;
use crate::engine::stats;
use crate::engine::trace::TraceEvent;
use crate::ids::{PokemonId, SideId};
use crate::state::BattlePhase;

impl BattleEngine {
    internal!(
        /// Showdown `start`: the leads run their switch-in (Intimidate, a weather …) as one batch,
        /// fastest first by action speed (a Choice Scarf counts), ties shuffled. Call once, before
        /// the first step.
        pub fn run_lead_switch_ins(&mut self) {
            self.forget_request();
            self.run_lead_switch_ins_inner();
            self.handed_back("run_lead_switch_ins");
        }
    );

    fn run_lead_switch_ins_inner(&mut self) {
        // Each lead's `switchIn`, side by side and slot by slot (Showdown's `start`): its
        // `BeforeSwitchIn` (Illusion) sees only the leads in before it — a Neutralizing Gas
        // holder among the later ones is not on the field yet.
        let leads: Vec<crate::state::ActiveSlots> = [SideId::P1, SideId::P2]
            .iter()
            .map(|side| std::mem::take(&mut self.state.side_mut(*side).active))
            .collect();
        for (side, slots) in [SideId::P1, SideId::P2].into_iter().zip(&leads) {
            self.state.side_mut(side).active =
                crate::state::ActiveSlots::repeated(None, slots.len());
        }
        for (side, slots) in [SideId::P1, SideId::P2].into_iter().zip(&leads) {
            for (slot, lead) in slots.iter().enumerate() {
                self.state.side_mut(side).active[slot] = *lead;
                if let Some(lead) = lead {
                    // Its `switchIn` starts its ability state, in this order (R-M8-182).
                    self.state.stamp_ability_order(*lead);
                    let mut context =
                        BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
                    context.take_disguise(*lead);
                    context.species_before_switch_in(*lead);
                    if let Some(position) = self.rules.topology.position(side, slot as u8)
                        && let Some(sighting) =
                            self.state.pokemon(*lead).map(crate::engine::sighting_of)
                    {
                        let seen_as = self.seen_as(*lead);
                        self.trace.push(TraceEvent::LeadSentOut {
                            pokemon: *lead,
                            position,
                            seen_as,
                            sighting,
                        });
                    }
                }
            }
        }
        // The `start` action's `Update` (Gen 1-4), then the leads' `runSwitch` action's.
        if self.rules.update.after_lead_placement {
            self.run_update(PendingFaints::Processed);
        }
        let leads = self.speed_ordered(self.leads());
        // Showdown's leads come in on turn 0, `activeTurns` 0 (Gen 5+ Truant's `onStart` asks):
        // the start-of-battle `endTurn` that `create_new` stands in for counts them to 1 after.
        self.set_active_turns(&leads, 0);
        self.run_switch_ins(&leads);
        self.set_active_turns(&leads, 1);
        self.run_update(PendingFaints::Processed);
        // A lead ordered out by the leads' switch-in (Eject Pack after an Intimidate): Showdown's
        // `start` ends with the replacement request, and the start-of-battle `endTurn` that
        // `BattleEngine::try_new` stands in for waits for it — until then it is turn 0 and the
        // leads are newly in, on no turn yet.
        if self.mid_turn_replacement_needed() {
            self.state.turn = 0;
            for pokemon in self.active_pokemon() {
                if let Some(pokemon) = self.state.pokemon_mut(pokemon) {
                    pokemon.active_turns = 0;
                    pokemon.history.newly_switched = true;
                }
            }
            self.pending = PendingExecution::Start;
            self.set_phase(BattlePhase::ForcedSwitch);
        } else {
            // The start-of-battle `endTurn`: the first turn's top (`turn_start_items`), then its
            // rules (Gen 1: two teams that only Transform).
            self.turn_start_items();
            self.end_turn_rules();
        }
    }

    fn set_active_turns(&mut self, pokemon: &[PokemonId], turns: u16) {
        for &id in pokemon {
            if let Some(pokemon) = self.state.pokemon_mut(id) {
                pokemon.active_turns = turns;
            }
        }
    }

    internal!(
        /// The ties `run_lead_switch_ins` draws: each tied lead with its action speed (the group),
        /// in the order the SpeedTie decisions are drawn. Lets a replay plan them from the order
        /// Showdown reported.
        pub fn lead_speed_ties(&self) -> Vec<(PokemonId, u32)> {
            let speeds = self.lead_speeds();
            speeds
                .iter()
                .filter(|(id, speed)| speeds.iter().any(|(other, s)| other != id && s == speed))
                .copied()
                .collect()
        }
    );

    internal!(
        /// Every lead with the action speed `run_lead_switch_ins` orders it by (fastest first, the
        /// ties as drawn): lets a replay place the leads' silent draws (DESIGN.md R-M8-84).
        pub fn lead_speeds(&self) -> Vec<(PokemonId, u32)> {
            self.leads()
                .into_iter()
                .map(|id| (id, stats::action_speed(&self.state, &self.rules, id, None)))
                .collect()
        }
    );

    /// The Pokémon on the field, in position order.
    fn leads(&self) -> Vec<PokemonId> {
        [SideId::P1, SideId::P2]
            .into_iter()
            .flat_map(|side| self.state.side(side).active.iter().flatten().copied())
            .collect()
    }
}
