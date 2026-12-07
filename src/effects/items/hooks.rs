//! The engine's ways into an item's behavior: a hit's refusal, a status set, the offense
//! modified.

use super::behavior::ItemBehavior;
use crate::engine::{
    BattleContext, EffectSource, OffensiveStatContext, TryHitContext, TryHitResult,
    TrySetStatusContext, TrySetStatusResult,
};
use crate::ids::PokemonId;
use crate::state::NonVolatileStatus;

pub fn try_hit(behavior: &ItemBehavior, ctx: &mut TryHitContext<'_>) -> TryHitResult {
    behavior
        .try_hit
        .map_or(TryHitResult::Allow, |handler| handler(ctx))
}

pub fn try_set_status(
    behavior: &ItemBehavior,
    ctx: &TrySetStatusContext<'_>,
) -> TrySetStatusResult {
    behavior
        .try_set_status
        .map_or(TrySetStatusResult::Allow, |handler| handler(ctx))
}

pub fn after_set_status(
    behavior: &ItemBehavior,
    ctx: &mut BattleContext<'_>,
    target: PokemonId,
    status: NonVolatileStatus,
    source: EffectSource,
) {
    if let Some(handler) = behavior.after_set_status {
        handler(ctx, target, status, source);
    }
}

/// The handler's `chainModify` for the move, if any.
pub fn modify_offense(behavior: &ItemBehavior, ctx: &mut OffensiveStatContext<'_>) -> Option<u32> {
    behavior
        .modify_offense
        .and_then(|ordered| (ordered.handler)(ctx))
}
