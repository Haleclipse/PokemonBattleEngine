//! The focus items outside a move's hits (DESIGN.md R196): the move's own hits are the
//! `MovePipeline`'s (`HoldsForTheMove`), Focus Band and Gen 5+ Focus Sash also answer a
//! `DamageRequest` (`damage_resolution`).

use crate::effects::items::HoldsForTheMove;
use crate::engine;
use crate::engine::{EffectSource, TraceEvent};
use crate::ids::PokemonId;

use super::BattleContext;

impl<'a> BattleContext<'a> {
    /// Gen 4 Focus Sash and the confusion self-hit (issues.md I39: pokeplatinum
    /// `subscript_hurt_self_in_confusion` → `CheckHoldOnWith1HP`, then the follow-up message's
    /// `RemoveItem`): a holder at full HP whose sash is Gen 4's (`HoldsForTheMove::FromFullHp`) is
    /// left at 1 and the sash is used up. `amount` as it now lands.
    pub(crate) fn focus_sash_holds_self_hit(&mut self, holder: PokemonId, amount: u16) -> u16 {
        let full_and_lethal = self
            .state
            .pokemon(holder)
            .is_some_and(|pokemon| pokemon.hp == pokemon.max_hp && amount >= pokemon.hp);
        if full_and_lethal
            && engine::item_handler(self.state, self.rules, holder, |b| {
                b.holds_for_the_move == Some(HoldsForTheMove::FromFullHp)
            })
            && let Some(item) = self.consume_item(holder)
        {
            let held = self
                .state
                .pokemon(holder)
                .map_or(amount, |pokemon| pokemon.hp - 1);
            // Traced as every other hold is (the replay reads a sash's hold off it).
            self.trace.push(TraceEvent::DamageReduced {
                target: holder,
                requested: amount,
                applied: held,
                by: EffectSource::Item {
                    pokemon: holder,
                    item,
                },
            });
            held
        } else {
            amount
        }
    }
}
