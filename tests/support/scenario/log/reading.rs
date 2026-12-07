//! What reading a generation's log needs to know about its rules (`LogReading`).

use std::collections::BTreeMap;

use pokemon_battle_engine::dex::{PrimaryEffect, ResolvedDex, SecondaryEffect, StatusMoveEffect};
use pokemon_battle_engine::ids::MoveId;
use pokemon_battle_engine::rules::ResolvedRules;
use pokemon_battle_engine::state::{NonVolatileStatus, VolatileConditionKind};

use crate::support::scenario::tape_template::status_id;

/// What reading a generation's log needs to know about its rules.
#[derive(Debug, Clone, Default)]
pub struct LogReading {
    /// The generation's poison / burn and Leech Seed act right after the user's own action
    /// (Gen 2, `StatusResidualTiming::AfterOwnAction`), so their HP commits before the residual
    /// marker belong to that action.
    pub status_after_action: bool,
    /// Moves whose hit thaws a frozen target (`engine::thaws_target_on_hit`), by name: their
    /// target's `-curestatus … frz` belongs to the hit, not to the target's own turn.
    pub thawing_moves: std::collections::BTreeSet<String>,
    /// Moves with a flinch secondary, by name: a victim's `cant … flinch` belongs to the last of
    /// them that hit it, not to a later hit that cannot flinch (Lava Plume after Stomp).
    pub flinching_moves: std::collections::BTreeSet<String>,
    /// Gen 1 (`ConditionRules::flinch_clears_recharge`, the gen1 mod's `flinch.onStart`): a
    /// flinch clears a recharge, so a frame without the `mustrecharge` a recharge move left
    /// shows a flinch nothing else does (R-M8-105).
    pub flinch_clears_recharge: bool,
    /// Moves their user must recharge after (Showdown `recharge`: Hyper Beam), by name.
    pub recharge_moves: std::collections::BTreeSet<String>,
    /// Moves with crash damage, by name: damage on their user with no source (Gen 1-4) or from
    /// a crash condition (`[from] highjumpkick`, Gen 5+) is their crash.
    pub crashing_moves: std::collections::BTreeSet<String>,
    /// Moves that cure their target's status (Purify; Jungle Healing and Lunar Blessing on their
    /// user's side), by name, each with the one status it cures, if only one (Worry Seed's
    /// sleep, R-M8-103): the target's `-curestatus` of it within them is the move's, not the
    /// target waking up or thawing on its own turn.
    pub curing_moves: BTreeMap<String, Option<&'static str>>,
    /// The curing moves aimed at the user's own side (Jungle Healing, Lunar Blessing: `allies`;
    /// Aromatherapy, Heal Bell: `allyTeam`): a foe's `-curestatus` within them is its own
    /// (R-M8-113).
    pub own_side_curing_moves: std::collections::BTreeSet<String>,
    /// Abilities whose `Update` cures a status (Immunity, Insomnia, Vital Spirit, Limber, Water
    /// Veil, Magma Armor …), by name: the `-curestatus` right after their `-activate` is the
    /// ability's, not the holder waking or thawing on its own turn. Another ability's
    /// `-activate` (Quick Draw's priority chance) says nothing about a cure that follows
    /// (DESIGN.md R-M8-49).
    pub curing_abilities: std::collections::BTreeSet<String>,
}

impl LogReading {
    pub fn for_rules(rules: &ResolvedRules, dex: &ResolvedDex) -> Self {
        Self {
            status_after_action: rules.status().residual_timing
                == pokemon_battle_engine::rules::StatusResidualTiming::AfterOwnAction,
            // (Gen 2 Tri Attack thaws when its `statusRoll` is a burn.)
            thawing_moves: dex
                .moves()
                .iter()
                .filter(|m| {
                    pokemon_battle_engine::engine::thaws_target_on_hit(rules, m, None)
                        || (m.behavior.status_pick_before_chance
                            && pokemon_battle_engine::engine::thaws_target_on_hit(
                                rules,
                                m,
                                Some(NonVolatileStatus::Burn),
                            ))
                })
                .map(|m| m.name.clone())
                .collect(),
            flinching_moves: dex
                .moves()
                .iter()
                .filter(|m| {
                    m.secondaries.iter().any(|s| {
                        s.effect == SecondaryEffect::Volatile(VolatileConditionKind::Flinch)
                    })
                })
                .map(|m| m.name.clone())
                .collect(),
            flinch_clears_recharge: rules.conditions().flinch_clears_recharge,
            recharge_moves: dex
                .moves()
                .iter()
                .filter(|m| m.flags.recharge)
                .map(|m| m.name.clone())
                .collect(),
            crashing_moves: dex
                .moves()
                .iter()
                .filter(|m| m.behavior.crash_damage)
                .map(|m| m.name.clone())
                .collect(),
            curing_abilities: dex
                .abilities()
                .iter()
                .filter(|ability| {
                    matches!(
                        pokemon_battle_engine::engine::ability_behavior(rules, ability.id).update,
                        Some(
                            pokemon_battle_engine::effects::abilities::AbilityUpdate::CureStatus(_)
                        )
                    )
                })
                .map(|ability| ability.name.clone())
                .collect(),
            own_side_curing_moves: dex
                .moves()
                .iter()
                .filter(|m| {
                    matches!(
                        m.target,
                        pokemon_battle_engine::rules::TargetPattern::UserAndAllies
                            | pokemon_battle_engine::rules::TargetPattern::UserTeam
                            | pokemon_battle_engine::rules::TargetPattern::UserSide
                    )
                })
                .map(|m| m.name.clone())
                .collect(),
            curing_moves: dex
                .moves()
                .iter()
                .filter_map(|m| {
                    let any = matches!(
                        m.primary_effect,
                        PrimaryEffect::Status(StatusMoveEffect::CureTarget(_))
                    ) || pokemon_battle_engine::effects::moves::cures_targets(m.id);
                    // Worry Seed cures the sleep its Insomnia would (`onHit`: `target.status ===
                    // 'slp'`); Wake-Up Slap, Smelling Salts their own status as they hit
                    // (R-M8-93); Gen 5+ Uproar wakes the sleepers as it hits.
                    let only = if m.id == MoveId::WORRY_SEED
                        || (m.behavior.uproar
                            && rules.conditions().uproar.wake
                                == pokemon_battle_engine::rules::UproarWake::OnHit)
                    {
                        Some("slp")
                    } else {
                        m.behavior.cures_target_status.map(status_id)
                    };
                    (any || only.is_some()).then(|| (m.name.clone(), only))
                })
                .collect(),
        }
    }
}
