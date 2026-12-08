//! The reactions a hit sets off by chance (`chance_reactions`): Effect Spore, Cute Charm, Cursed
//! Body, Poison Touch …

use pokemon_battle_engine::dex::ResolvedMove;
use pokemon_battle_engine::ids::PokemonId;
use pokemon_battle_engine::rules::ResolvedRules;
use pokemon_battle_engine::state::{
    BattleState, NonVolatileStatus, RandomOverride, RandomRequestKind,
};

use crate::support::scenario::model::{ActionOracle, Who};
use crate::support::scenario::plan::{Stage, StagedTape, who_to_id};
use crate::support::status_id;

/// One hit that reached a target's body, for the chance reactions that follow it.
pub(in crate::support::scenario) struct ChanceReactionHit<'a> {
    pub(in crate::support::scenario) state: &'a BattleState,
    pub(in crate::support::scenario) rules: &'a ResolvedRules,
    pub(in crate::support::scenario) actor: PokemonId,
    pub(in crate::support::scenario) target: PokemonId,
    pub(in crate::support::scenario) move_def: &'a ResolvedMove,
    pub(in crate::support::scenario) oracle: &'a ActionOracle,
    pub(in crate::support::scenario) behind_substitute: bool,
    /// The HP the hit took off its target.
    pub(in crate::support::scenario) dealt: u16,
    /// Whether a reaction reported after this many hits belongs to this hit (R-M8-134: not a
    /// later one, whose roll failed — Mental Herb may have cured what an earlier one took).
    pub(in crate::support::scenario) reported_after: &'a dyn Fn(usize) -> bool,
    pub(in crate::support::scenario) sleep_duration: Option<u16>,
    /// The user still has the ability it attacked with: no Mummy (or its kind) took it on an
    /// earlier hit (`ActionOracle::ability_taken_after`).
    pub(in crate::support::scenario) user_keeps_ability: bool,
}

/// The chance reactions after a hit's ordered ones (engine `hit_reactions`), in the engine's
/// order: the target's Effect Spore or Cursed Body, then the user's Poison Touch / Toxic Chain.
/// The one that took is the one reported after this hit; the other hits' rolls failed (a later
/// one changes nothing while the status stays; Cursed Body stops rolling once the move is
/// disabled for good). A hit on a Substitute reacts to
/// nothing, but a candidate damage roll that breaks it sooner meets them: optional decisions.
pub(in crate::support::scenario) fn chance_reactions(
    staged: &mut StagedTape,
    hit: ChanceReactionHit<'_>,
    cursed_body_done: &mut bool,
) {
    use pokemon_battle_engine::rules::EffectSporeRoll;
    let ChanceReactionHit {
        state,
        rules,
        actor,
        target,
        move_def,
        oracle,
        behind_substitute,
        dealt,
        reported_after,
        sleep_duration,
        user_keeps_ability,
    } = hit;
    let named = |who: &Option<Who>, id: PokemonId| {
        who.as_ref()
            .is_none_or(|who| who_to_id(state, who) == Some(id))
    };
    let push = |staged: &mut StagedTape, decision: RandomOverride| {
        staged.push(
            Stage::Reaction,
            if behind_substitute {
                decision.optional()
            } else {
                decision
            },
        );
    };
    let mut reactors = pokemon_battle_engine::engine::chance_reactors(state, rules, actor, target);
    // Core Enforcer's `onHit` runs before the hit's `DamagingHit` (`runMoveEffects`): an
    // ability it suppresses reacts to nothing — but not on a holder the hit knocked out, whose
    // `gastroacid` `addVolatile` refuses at 0 HP (Cursed Body still rolls, R-M11-231).
    let knocked_out = oracle
        .damages
        .iter()
        .any(|(who, hp)| *hp == 0 && who_to_id(state, who) == Some(target));
    if !behind_substitute
        && !knocked_out
        && move_def.behavior.hit_or_sub
            == Some(pokemon_battle_engine::effects::moves::HitOrSubEffect::SuppressAbilityOfMoved)
        && pokemon_battle_engine::engine::core_enforcer_suppresses(state, rules, target)
    {
        reactors.holder = None;
    }
    if let Some(roll) = pokemon_battle_engine::engine::effect_spore_roll(
        state, rules, reactors, actor, move_def, dealt,
    ) {
        let shown = oracle
            .contact_status
            .as_deref()
            .filter(|_| {
                !behind_substitute
                    && named(&oracle.contact_status_of, target)
                    && oracle
                        .contact_status_hits
                        .iter()
                        .any(|after| reported_after(*after))
            })
            .and_then(|shown| {
                [
                    NonVolatileStatus::Sleep,
                    NonVolatileStatus::Paralysis,
                    NonVolatileStatus::Poison,
                ]
                .into_iter()
                .find(|status| status_id(*status) == shown)
            });
        // A sleep Sweet Veil stopped (`contact_sleep_blocked`) was drawn all the same: the draw
        // came to sleep, and no duration follows it (R-M11-15).
        let drawn = shown.or_else(|| {
            (!behind_substitute
                && oracle
                    .contact_sleep_blocked
                    .iter()
                    .any(|after| reported_after(*after)))
            .then_some(NonVolatileStatus::Sleep)
        });
        match roll {
            EffectSporeRoll::ChanceThenSample(_) => {
                push(
                    staged,
                    RandomOverride::bool(RandomRequestKind::HitReaction, drawn.is_some()),
                );
                if let Some(status) = drawn {
                    let index = pokemon_battle_engine::engine::EFFECT_SPORE_SAMPLE
                        .iter()
                        .position(|s| *s == status)
                        .unwrap_or(0);
                    push(
                        staged,
                        RandomOverride::range(RandomRequestKind::Sample, index as u16),
                    );
                }
            }
            EffectSporeRoll::Percent => {
                let value = (0..100)
                    .find(|roll| pokemon_battle_engine::engine::effect_spore_status(*roll) == drawn)
                    .unwrap_or(99);
                push(
                    staged,
                    RandomOverride::range(RandomRequestKind::EffectSpore, value),
                );
            }
        }
        if shown == Some(NonVolatileStatus::Sleep)
            && let Some(duration) = sleep_duration
        {
            push(
                staged,
                RandomOverride::range(RandomRequestKind::Duration, duration),
            );
        }
    }
    if !*cursed_body_done
        && pokemon_battle_engine::engine::cursed_body_rolls(state, reactors, actor, move_def)
    {
        let took = !behind_substitute
            && oracle
                .cursed_body
                .iter()
                .any(|(after, of)| named(of, target) && reported_after(*after));
        push(
            staged,
            RandomOverride::bool(RandomRequestKind::HitReaction, took),
        );
        // Done once the last Disable it reported holds; a Mental Herb curing an earlier one
        // lets it roll on.
        *cursed_body_done = took
            && oracle
                .cursed_body
                .last()
                .is_some_and(|(after, _)| reported_after(*after));
    }
    if pokemon_battle_engine::engine::cute_charm_rolls(
        state, rules, reactors, actor, move_def, dealt,
    ) {
        let took = !behind_substitute
            && oracle.cute_charm.as_ref().is_some_and(|(_, of)| {
                named(of, target)
                    && oracle
                        .cute_charm_hits
                        .iter()
                        .any(|after| reported_after(*after))
            });
        push(
            staged,
            RandomOverride::bool(RandomRequestKind::HitReaction, took),
        );
    }
    if user_keeps_ability
        && pokemon_battle_engine::engine::dealt_hit_status(state, rules, reactors, target, move_def)
            .is_some()
    {
        let took = !behind_substitute
            && oracle.dealt_status.iter().any(|(who, after)| {
                who_to_id(state, who) == Some(target) && reported_after(*after)
            });
        push(
            staged,
            RandomOverride::bool(RandomRequestKind::HitReaction, took),
        );
    }
}
