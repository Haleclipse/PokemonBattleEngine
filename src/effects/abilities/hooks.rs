//! The engine's ways into an ability's behavior: switching in and out, a hit's reactions, an
//! item eaten, a status set, the offense modified.

use crate::dex::{MoveCategory, PokemonType};
use crate::engine::{
    BattleContext, DamageRequest, EffectSource, HealRequest, OffensiveStatContext, TryHitContext,
    TryHitResult, TrySetStatusContext, TrySetStatusResult,
};
use crate::ids::{ItemId, PokemonId};
use crate::state::NonVolatileStatus;

use super::behavior::AbilityBehavior;
use super::{berserk, trace, types};

/// Showdown `onEatItem` (the berry eaten, still held): Cheek Pouch heals its share of the
/// holder's HP (`heal`: truncated, at least 1; `TryHeal` refuses it under Heal Block); Ripen notes
/// whether the berry was a resist berry (`berryWeaken`), which halves the next hit the holder
/// takes; Cud Chew remembers the berry unless it was `taken` from another's hand (its `onEatItem`
/// skips Bug Bite and Pluck).
pub fn ate_item(
    ctx: &mut BattleContext<'_>,
    behavior: &AbilityBehavior,
    holder: PokemonId,
    item: ItemId,
    taken: bool,
) {
    if behavior.chews_the_cud && !taken {
        ctx.remember_for_cud_chew(holder, item);
    }
    if behavior.ripen {
        ctx.note_berry_weaken(holder, item);
    }
    if let Some(share) = behavior.eaten_berry_heal
        && let (Some(ability), Some(max_hp)) = (ctx.ability_of(holder), ctx.base_max_hp(holder))
    {
        let amount = share.apply_u16(max_hp).max(1);
        ctx.apply_heal(HealRequest {
            target: holder,
            amount,
            source: EffectSource::Ability {
                pokemon: holder,
                ability,
            },
            direct: false,
        });
    }
}

/// Showdown `onDamage` without a say in the damage: Berserk / Anger Shell note whether a move's
/// single strike hurt the holder.
pub fn damaged(ctx: &mut BattleContext<'_>, behavior: &AbilityBehavior, request: &DamageRequest) {
    if behavior.half_hp_boosts.is_some() {
        berserk::damaged(ctx, request);
    }
    // Gluttony's `onDamage`: the flag a Neutralizing Gas ending took down is up again.
    if behavior.gluttony && !request.kind.is_direct() {
        ctx.set_gluttony_waits(request.target, false);
    }
}

/// What a move dealt, for an `onAfterMoveSecondary` handler on one of the Pokémon it reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoveDamage {
    pub attacker: PokemonId,
    /// The move's type and category as it was used.
    pub move_type: PokemonType,
    pub category: MoveCategory,
    /// What the move took from the holder's HP over all its hits.
    pub to_holder: u16,
    /// What it took over all its targets (`move.totalDamage`).
    pub total: u16,
    /// The move struck several times (`move.multihit`).
    pub multi_hit: bool,
}

/// Showdown `onAfterMoveSecondary` on a Pokémon a move reached (not after a move Sheer Force
/// boosted): Color Change (Gen 5+), Berserk / Anger Shell.
pub fn after_move_secondary(
    ctx: &mut BattleContext<'_>,
    behavior: &AbilityBehavior,
    holder: PokemonId,
    dealt: MoveDamage,
) {
    if behavior.retypes_after_move {
        types::color_change(ctx, holder, dealt.move_type, dealt.category);
    }
    if let Some(boosts) = behavior.half_hp_boosts {
        let damage = if boosts.counts_every_target && dealt.multi_hit {
            dealt.total
        } else {
            dealt.to_holder
        };
        berserk::after_move_secondary(ctx, holder, dealt.attacker, boosts, damage, dealt.total);
    }
}

pub fn switch_out(ctx: &mut BattleContext<'_>, behavior: &AbilityBehavior, source: PokemonId) {
    if let Some(handler) = behavior.switch_out {
        handler(ctx, source);
    }
}

pub fn switch_in(ctx: &mut BattleContext<'_>, behavior: &AbilityBehavior, source: PokemonId) {
    if let Some(kind) = behavior.strong_weather
        && let Some(ability) = ctx.ability_of(source)
    {
        ctx.set_strong_weather(kind, source, ability);
    }
    if let Some(handler) = behavior.switch_in {
        handler(ctx, source);
    }
    if behavior.trace {
        trace::start(ctx, source);
    }
}

pub fn try_hit(behavior: &AbilityBehavior, ctx: &mut TryHitContext<'_>) -> TryHitResult {
    behavior
        .try_hit
        .map_or(TryHitResult::Allow, |handler| handler(ctx))
}

pub fn try_set_status(
    behavior: &AbilityBehavior,
    ctx: &TrySetStatusContext<'_>,
) -> TrySetStatusResult {
    behavior
        .try_set_status
        .map_or(TrySetStatusResult::Allow, |handler| handler(ctx))
}

pub fn after_set_status(
    behavior: &AbilityBehavior,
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
pub fn modify_offense(
    behavior: &AbilityBehavior,
    ctx: &mut OffensiveStatContext<'_>,
) -> Option<u32> {
    behavior
        .modify_offense
        .and_then(|ordered| (ordered.handler)(ctx))
}
