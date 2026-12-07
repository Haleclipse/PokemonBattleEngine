//! Focus Sash and Focus Band: armed before a hit, rolled, and holding the holder at 1 HP.

use crate::dex::ResolvedMove;
use crate::engine::context::EffectSource;
use crate::engine::damage::DamageAmount;
use crate::engine::move_pipeline::{ArmedFocusItem, MovePipeline};
use crate::engine::trace::TraceEvent;
use crate::ids::PokemonId;
use crate::state::RandomRequestKind;

impl MovePipeline<'_> {
    /// The target's focus item for the move (`ItemBehavior::holds_for_the_move`), when it has one
    /// and the move has not armed it yet.
    fn unarmed_focus_item(
        &self,
        target: PokemonId,
    ) -> Option<(crate::ids::ItemId, crate::effects::items::HoldsForTheMove)> {
        if self.focus_items.iter().any(|armed| armed.holder == target) {
            return None;
        }
        let (item, behavior) =
            crate::engine::held_item_with(self.state, self.rules, target, |b| {
                b.holds_for_the_move.is_some()
            })?;
        Some((item, behavior.holds_for_the_move?))
    }

    fn arm(
        &mut self,
        holder: PokemonId,
        item: crate::ids::ItemId,
        how: crate::effects::items::HoldsForTheMove,
    ) {
        self.focus_items.push(ArmedFocusItem {
            holder,
            item,
            how,
            held: false,
        });
    }

    /// Gen 4 Focus Sash (`onTryHit`): the move reached another Pokémon holding one at full HP —
    /// the sash holds for the rest of the move.
    pub(super) fn arm_focus_item(&mut self, actor: PokemonId, target: PokemonId) {
        if target != actor
            && self
                .state
                .pokemon(target)
                .is_some_and(|pokemon| pokemon.hp == pokemon.max_hp)
            && let Some((item, how @ crate::effects::items::HoldsForTheMove::FromFullHp)) =
                self.unarmed_focus_item(target)
        {
            self.arm(target, item, how);
        }
    }

    /// Gen 3-4 Focus Band (`ConditionRules::focus_band_lasts_the_move`, issues.md I38): every hit
    /// of the move on the holder rolls — a Substitute's included — until one succeeds; from then
    /// on the band holds for the rest of the move.
    pub(super) fn roll_focus_band(&mut self, target: PokemonId) {
        if !self.rules.conditions.focus_band_lasts_the_move {
            return;
        }
        let Some((item, how @ crate::effects::items::HoldsForTheMove::OnChance)) =
            self.unarmed_focus_item(target)
        else {
            return;
        };
        let chance = self.rules.conditions.focus_band_chance;
        if self.state.rng.roll_ratio_for(
            RandomRequestKind::FocusBand,
            chance.numerator,
            chance.denominator,
        ) {
            self.arm(target, item, how);
        }
    }

    /// An armed focus item's hold (Gen 4 Focus Sash's condition `onDamage`, priority 0: ahead of
    /// Endure and False Swipe; Gen 3-4 Focus Band's `focusBanded`): a hit that would knock its
    /// holder out leaves it at 1 — not a hit a Substitute takes. `amount` as it now lands.
    pub(super) fn focus_item_holds(
        &mut self,
        target: PokemonId,
        amount: DamageAmount,
        move_def: &ResolvedMove,
    ) -> DamageAmount {
        let Some(index) = self
            .focus_items
            .iter()
            .position(|armed| armed.holder == target)
        else {
            return amount;
        };
        let Some(pokemon) = self.state.pokemon(target) else {
            return amount;
        };
        let behind_substitute = !move_def.flags.bypass_substitute
            && pokemon
                .volatiles
                .contains(crate::state::VolatileConditionKind::Substitute);
        if behind_substitute || pokemon.hp == 0 || amount.0 < pokemon.hp {
            return amount;
        }
        let held = DamageAmount(pokemon.hp - 1);
        let armed = &mut self.focus_items[index];
        armed.held = true;
        let item = armed.item;
        if armed.how == crate::effects::items::HoldsForTheMove::OnChance {
            self.trace.push(TraceEvent::ItemActivated {
                holder: target,
                item,
            });
        }
        self.trace.push(TraceEvent::DamageReduced {
            target,
            requested: amount.0,
            applied: held.0,
            by: EffectSource::Item {
                pokemon: target,
                item,
            },
        });
        held
    }
}
