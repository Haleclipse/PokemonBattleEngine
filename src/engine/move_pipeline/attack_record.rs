//! What a move's hits leave on the target they reached: its attack record and Rage Fist's
//! count (Showdown `gotAttacked`, `timesAttacked`).

use crate::dex::{MoveCategory, ResolvedMove};
use crate::effects::moves::Announcement;
use crate::engine::{HitOutcome, MovePipeline};
use crate::ids::PokemonId;
use crate::state::AttackRecord;

impl MovePipeline<'_> {
    /// Showdown `gotAttacked` and `timesAttacked` after a move's hits on one target: a target
    /// the last hit reached (its HP, or its body for a status move) records the attack, and
    /// a damaging move's hits count towards Rage Fist. A last hit on a Substitute records
    /// nothing from Gen 4 (`spreadMoveHit` drops such a target from the move's list); Gen 3
    /// records it with no HP taken (`HitRules::records_substitute_hits`: the gen3 `tryMoveHit`'s
    /// `gotAttacked` whatever the hit did; pokeemerald's `MOVEEND_MIRROR_MOVE` writes the taken
    /// move unless it had no effect). Mirror Move finds it, Counter does not: Gen 3's answers
    /// HP damage (`onDamage`), R-M8-102.
    pub(super) fn record_attack(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
        outcomes: &[HitOutcome],
    ) {
        let move_id = move_def.id;
        if actor == target {
            return;
        }
        let damage = match outcomes.last() {
            Some(HitOutcome::Damaged { amount, .. }) => Some(amount.0),
            Some(HitOutcome::Effect { .. }) => None,
            Some(HitOutcome::SubstituteDamaged { .. })
                if self.rules.hits.records_substitute_hits =>
            {
                None
            }
            _ => return,
        };
        let position = self.state.active_position(actor, &self.rules.topology);
        // The category the move was used with, not the dex's, for a move whose own
        // `onModifyMove` changes it — Shell Side Arm's estimate, Photon Geyser's and Light That
        // Burns the Sky's stats, a Terastallized Tera Blast's (R-M8-174): Showdown's
        // `getCategory(move)` reads the ActiveMove, which Counter and Mirror Coat answer
        // (DESIGN.md R-M8-44). Every other move's category (Gen 2-3's type-based one, Beat Up's
        // own) is the dex's (DESIGN.md R-M8-45) — but a Max Move's or a Z-Move's, which takes the
        // base move's category into the ActiveMove (`getActiveMaxMove` / `getActiveZMove`;
        // the dex has the Max Moves Physical): a Max Overgrowth from Giga Drain is special to
        // Counter (R-M9-40).
        let category = if move_def.behavior.announcement == Some(Announcement::Category)
            || move_def.behavior.category_by_stats
            || move_def.behavior.tera_blast
            || self.z_powered
        {
            move_def.category
        } else {
            self.dex
                .move_by_id(move_id)
                .map_or(MoveCategory::Status, |m| m.category)
        };
        if let Some(pokemon) = self.state.pokemon_mut(target) {
            pokemon
                .history
                .attacked_by
                .retain(|record| record.source != actor);
            pokemon.history.attacked_by.push(AttackRecord {
                source: actor,
                damage,
                move_id,
                position,
                category,
                damaging_hit_only: false,
            });
            pokemon.history.attacked_this_turn.push(AttackRecord {
                source: actor,
                damage,
                move_id,
                position,
                category,
                damaging_hit_only: false,
            });
            if damage.is_some() {
                pokemon.history.times_attacked = pokemon
                    .history
                    .times_attacked
                    .saturating_add(outcomes.len() as u16);
            }
        }
    }
}
