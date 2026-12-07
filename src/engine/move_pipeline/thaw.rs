//! A frozen Pokémon thawed by a move (`-curestatus … frz`): the user of a `defrost` move, or
//! a target a hit thaws.

use crate::dex::ResolvedMove;
use crate::engine::{BattleContext, MovePipeline};
use crate::ids::PokemonId;
use crate::state::NonVolatileStatus;

impl MovePipeline<'_> {
    /// A frozen user of a `defrost` move: thawed now (Gen 3+), or — returned `true` — once the
    /// move has landed (Gen 2).
    pub(super) fn defrost_user(&mut self, actor: PokemonId, move_def: &ResolvedMove) -> bool {
        use crate::rules::DefrostUser;
        let frozen = self
            .state
            .pokemon(actor)
            .is_some_and(|p| p.has_status(NonVolatileStatus::Freeze));
        if !frozen || !move_def.flags.defrost {
            return false;
        }
        match self.rules.status.lifecycle.defrost_user {
            DefrostUser::SkipsRoll | DefrostUser::AfterRoll => {
                self.thaw(actor, crate::engine::CureReason::Move(move_def.id));
                false
            }
            DefrostUser::AfterMove => true,
            DefrostUser::Never => false,
        }
    }

    /// Cures a frozen Pokémon (`-curestatus … frz`).
    pub(super) fn thaw(&mut self, pokemon: PokemonId, reason: crate::engine::CureReason) {
        if self
            .state
            .pokemon(pokemon)
            .is_some_and(|p| p.has_status(NonVolatileStatus::Freeze))
        {
            let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
            ctx.cure_status(pokemon, reason);
        }
    }
}
