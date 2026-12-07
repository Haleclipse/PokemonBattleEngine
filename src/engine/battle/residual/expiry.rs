//! The end of the turn's expiry, and Gen 3 Follow Me's slot condition ending with the turn.

use crate::engine::battle::engine::BattleEngine;
use crate::engine::context::BattleContext;
use crate::engine::trace::TraceEvent;
use crate::ids::SideId;
use crate::state::VolatileConditionKind;

impl BattleEngine {
    /// Gen 3 Follow Me's slot condition lasts the turn: it ends on whoever stands there (seen on
    /// the user, `VolatileStarted`).
    fn clear_follow_me_slots(&mut self, side: SideId) {
        for slot in std::mem::take(&mut self.state.side_mut(side).follow_me_slots) {
            if let Some(target) = self.state.side(side).active.get(slot).copied().flatten() {
                self.trace.push(TraceEvent::VolatileEnded {
                    target,
                    kind: VolatileConditionKind::FollowMe,
                    seen: true,
                });
            }
        }
    }

    /// The end of the turn's expiry; `positioned` (Gen 2+) leaves the volatiles', sides' and
    /// field's durations to their residual handlers (`collect_durations`).
    pub(in crate::engine::battle) fn expire_conditions_end_turn(&mut self, positioned: bool) {
        // Gen 1 binding's `duration`s (§30.9).
        self.tick_binding();
        if positioned {
            for side in [SideId::P1, SideId::P2] {
                self.clear_follow_me_slots(side);
            }
            return;
        }
        let turn = self.state.turn;
        let pokemon_ids = self.state.pokemon_ids().collect::<Vec<_>>();
        // Showdown `twoturnmove` (duration 2): ticked at the end of the charging turn and of
        // the attacking turn, ending after the latter.
        for pokemon_id in pokemon_ids.iter().copied() {
            // Gen 1's charge has no duration (`ChargeModel::Gen1`).
            if !self.rules.two_turn.gen1() {
                self.tick_volatile(pokemon_id, VolatileConditionKind::TwoTurnMove);
            }
            // Showdown `stall` (duration 2): Protect's counter survives exactly one turn.
            self.tick_volatile(pokemon_id, VolatileConditionKind::Stall);
            // Showdown `mustrecharge` (duration 2): gone at BeforeMove, or after the next turn.
            self.tick_volatile(pokemon_id, VolatileConditionKind::MustRecharge);
            // Showdown `toxic` (duration 1): a Poison type's sure-hit Toxic, for the turn.
            self.tick_volatile(pokemon_id, VolatileConditionKind::SureHit);
            // Showdown `magiccoat` (duration 1): the coat lasts the turn (Gen 4 ended it as it
            // reflected, §42.8).
            self.tick_volatile(pokemon_id, VolatileConditionKind::MagicCoat);
            // Showdown `snatch` and `mefirst` (duration 1) too.
            self.tick_volatile(pokemon_id, VolatileConditionKind::Snatch);
            self.tick_volatile(pokemon_id, VolatileConditionKind::MeFirst);
            // Showdown `allyswitch` (duration 2): the counter survives a turn.
            self.tick_volatile(pokemon_id, VolatileConditionKind::AllySwitch);
            // Chilly Reception's announcement (duration 1).
            self.tick_volatile(pokemon_id, VolatileConditionKind::ChillyReception);
            // Focus Punch's, Beak Blast's, Shell Trap's (duration 1).
            self.tick_volatile(pokemon_id, VolatileConditionKind::FocusPunch);
            self.tick_volatile(pokemon_id, VolatileConditionKind::BeakBlast);
            self.tick_volatile(pokemon_id, VolatileConditionKind::ShellTrap);
            self.tick_volatile(pokemon_id, VolatileConditionKind::Counter);
            self.tick_volatile(pokemon_id, VolatileConditionKind::MirrorCoat);
            // Gen 2+ Bide's `duration`: past its release turn it just ends.
            self.tick_volatile(pokemon_id, VolatileConditionKind::Bide);
            // Rollout / Ice Ball (`duration` 1, back to 2 by each of the first four hits).
            self.tick_volatile(pokemon_id, VolatileConditionKind::Rolling);
        }
        for pokemon_id in pokemon_ids {
            let expired = self
                .state
                .pokemon_mut(pokemon_id)
                .map(|pokemon| pokemon.volatiles.expire_end_turn(turn))
                .unwrap_or_default();
            for kind in expired {
                self.trace.push(TraceEvent::VolatileEnded {
                    target: pokemon_id,
                    kind,
                    seen: true,
                });
            }
        }

        for side in [SideId::P1, SideId::P2] {
            self.clear_follow_me_slots(side);
            let expired = self.state.side_mut(side).conditions.tick_end_turn(
                !self.rules.conditions.tailwind_ticks_first,
                !self.rules.conditions.side_protections.tick_first,
            );
            for kind in expired {
                self.trace
                    .push(TraceEvent::SideConditionEnded { side, kind });
            }
        }

        let expiry = self.state.field.tick_end_turn();
        for kind in expiry.conditions {
            self.trace.push(TraceEvent::FieldConditionEnded { kind });
        }
        if let Some(terrain) = expiry.terrain {
            self.trace.push(TraceEvent::TerrainChanged {
                from: Some(terrain),
                to: None,
            });
            // Showdown `clearTerrain` → `eachEvent('TerrainChange')` (Quark Drive).
            BattleContext::new(&mut self.state, &self.rules, &mut self.trace).terrain_changed();
        }
    }
}
