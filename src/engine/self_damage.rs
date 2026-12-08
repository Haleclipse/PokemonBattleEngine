//! Who takes the damage a Pokémon deals itself (a confusion self-hit, a crash).
use crate::ids::PokemonId;
use crate::rules::ResolvedRules;
use crate::state::{BattleState, VolatileConditionKind};

/// Who takes damage a Pokémon deals itself (a confusion self-hit, a crash).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SelfDamageRecipient {
    Own,
    /// Gen 1: behind its own Substitute, the foe's Substitute takes it.
    FoeSubstitute(PokemonId),
    /// Gen 1: behind its own Substitute with no foe Substitute, nothing is dealt.
    Nothing,
}

/// Gen 1 (Showdown `directDamage`, not Stadium): confusion and Jump Kick / High Jump Kick crash
/// damage taken behind the Pokémon's own Substitute strikes the foe's Substitute instead, or
/// nothing when the foe has none (`ConditionRules::substitute_gen1`).
pub(crate) fn self_damage_recipient(
    state: &BattleState,
    rules: &ResolvedRules,
    actor: PokemonId,
) -> SelfDamageRecipient {
    let behind_substitute = |id: PokemonId| {
        state
            .pokemon(id)
            .is_some_and(|p| p.volatiles.contains(VolatileConditionKind::Substitute))
    };
    if !rules.conditions.substitute_gen1 || !behind_substitute(actor) {
        return SelfDamageRecipient::Own;
    }
    match state
        .pokemon(actor)
        .and_then(|p| state.side(p.side.other()).active.first().copied().flatten())
        .filter(|foe| behind_substitute(*foe))
    {
        Some(foe) => SelfDamageRecipient::FoeSubstitute(foe),
        None => SelfDamageRecipient::Nothing,
    }
}
