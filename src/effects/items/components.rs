//! The item behavior components (`effects::BehaviorComponent`, DESIGN.md §25.1): which Showdown
//! callbacks each field of `ItemBehavior` stands for. A table.

use super::behavior::{
    BasePowerBoost, BoostFilter, EatEffect, FieldItemWhen, HoldsForTheMove, ItemBehavior,
    UsedOnField,
};
use crate::effects::BehaviorComponent;

/// The item behavior components (`effects::BehaviorComponent`, DESIGN.md §25.1).
pub(super) const COMPONENTS: &[BehaviorComponent<ItemBehavior>] = &[
    BehaviorComponent {
        // A Plate's `onPlate` (Arceus's type and Judgment).
        source_callbacks: |h| match h.plate {
            Some(_) => &["onPlate"],
            None => &[],
        },
        disable: |h| h.plate = None,
    },
    BehaviorComponent {
        // A Memory's `onMemory` (Silvally's type and Multi-Attack).
        source_callbacks: |h| match h.memory {
            Some(_) => &["onMemory"],
            None => &[],
        },
        disable: |h| h.memory = None,
    },
    BehaviorComponent {
        // A Drive's `onDrive` (Techno Blast).
        source_callbacks: |h| match h.drive {
            Some(_) => &["onDrive"],
            None => &[],
        },
        disable: |h| h.drive = None,
    },
    BehaviorComponent {
        // A Primal Orb's reversion is its `onSwitchIn` (the seeds' and Choice items' is
        // `onStart`).
        source_callbacks: |h| {
            if h.primal_orb { &["onSwitchIn"] } else { &[] }
        },
        disable: |h| h.primal_orb = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.take_refusal.is_some() || h.refuses_take_always {
                &["onTakeItem"]
            } else {
                &[]
            }
        },
        disable: |h| {
            h.take_refusal = None;
            h.refuses_take_always = false;
        },
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.sticks_to_contact { &["onHit"] } else { &[] }
        },
        disable: |h| h.sticks_to_contact = false,
    },
    BehaviorComponent {
        // Gen 4+ `onBasePower`; the same boost as `onModifyAtk` / `onModifySpA` in Gen 3 and
        // `onModifyDamage` in Gen 2 for a type-boosting item.
        source_callbacks: |h| match h.base_power_boost {
            Some(BasePowerBoost {
                filter: BoostFilter::MoveType(_),
                ..
            }) => &[
                "onBasePower",
                "onModifyAtk",
                "onModifySpA",
                "onModifyDamage",
            ],
            Some(_) => &["onBasePower"],
            None => &[],
        },
        disable: |h| h.base_power_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.final_damage_boost {
            Some(_) => &["onModifyDamage"],
            None => &[],
        },
        disable: |h| h.final_damage_boost = None,
    },
    BehaviorComponent {
        // Gen 4: `onBasePower` only sets the volatile that gates the recoil.
        source_callbacks: |h| match h.damage_phase2 {
            Some(_) => &["onModifyDamagePhase2", "onBasePower"],
            None => &[],
        },
        disable: |h| h.damage_phase2 = None,
    },
    BehaviorComponent {
        // Gen 4's Life Orb recoil lives in the `lifeorb` volatile its `onBasePower` sets.
        source_callbacks: |h| match (h.after_move_self, h.damage_phase2) {
            (Some(_), Some(_)) => &["onAfterMoveSecondarySelf", "onBasePower"],
            (Some(_), None) => &["onAfterMoveSecondarySelf"],
            (None, _) => &[],
        },
        disable: |h| h.after_move_self = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.modify_speed {
            Some(_) => &["onModifySpe"],
            None => &[],
        },
        disable: |h| h.modify_speed = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.weather_and_powder_immune {
                &["onImmunity", "onTryHit"]
            } else {
                &[]
            }
        },
        disable: |h| h.weather_and_powder_immune = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.umbrella {
                &["onStart", "onUpdate", "onEnd"]
            } else {
                &[]
            }
        },
        disable: |h| h.umbrella = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.try_hit {
            Some(_) => &["onTryHit"],
            None => &[],
        },
        disable: |h| h.try_hit = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.try_set_status {
            Some(_) => &["onSetStatus"],
            None => &[],
        },
        disable: |h| h.try_set_status = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.after_set_status {
            Some(_) => &["onAfterSetStatus"],
            None => &[],
        },
        disable: |h| h.after_set_status = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.modify_offense {
            Some(_) => &["onModifyAtk", "onModifySpA"],
            None => &[],
        },
        disable: |h| h.modify_offense = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.damaging_hit_reaction {
            Some(_) => &["onDamagingHit"],
            None => &[],
        },
        disable: |h| h.damaging_hit_reaction = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.pops_on_substitute_hit {
                &["onAfterSubDamage", "onStart"]
            } else {
                &[]
            }
        },
        disable: |h| h.pops_on_substitute_hit = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.damage_resolution {
            Some(_) => &["onDamage"],
            None => &[],
        },
        disable: |h| h.damage_resolution = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.holds_for_the_move {
            Some(HoldsForTheMove::FromFullHp) => &["onTryHit"],
            Some(HoldsForTheMove::OnChance) => &["onDamage"],
            None => &[],
        },
        disable: |h| h.holds_for_the_move = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.pinch_priority {
                &["onBeforeTurn", "onCustap", "onFractionalPriority"]
            } else {
                &[]
            }
        },
        disable: |h| h.pinch_priority = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.used_on_hit {
            Some(_) => &["onDamagingHit"],
            None => &[],
        },
        disable: |h| h.used_on_hit = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.used_on_field {
            Some(UsedOnField {
                when: FieldItemWhen::Terrain(_),
                ..
            }) => &["onTerrainChange"],
            Some(UsedOnField {
                when: FieldItemWhen::TrickRoom,
                ..
            }) => &["onAnyPseudoWeatherChange"],
            None => &[],
        },
        disable: |h| h.used_on_field = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.refuses_ability_change {
                &["onSetAbility"]
            } else {
                &[]
            }
        },
        disable: |h| h.refuses_ability_change = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.frees_from_traps {
                &["onMaybeTrapPokemon", "onTrapPokemon"]
            } else {
                &[]
            }
        },
        disable: |h| h.frees_from_traps = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.eaten_after_a_hit {
            Some(_) => &["onAfterMoveSecondary"],
            None => &[],
        },
        disable: |h| h.eaten_after_a_hit = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.used_after_a_sound_move {
            Some(_) => &["onAfterMoveSecondarySelf"],
            None => &[],
        },
        disable: |h| h.used_after_a_sound_move = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.after_boost {
            Some(_) => &["onAfterBoost"],
            None => &[],
        },
        disable: |h| h.after_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.foe_after_boost {
            Some(_) => &["onFoeAfterBoost"],
            None => &[],
        },
        disable: |h| h.foe_after_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.copies_foe_raises {
                &["onUse", "onEnd"]
            } else {
                &[]
            }
        },
        disable: |h| h.copies_foe_raises = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.ejects_after_a_drop {
                &["onUseItem", "onUse", "onEnd"]
            } else {
                &[]
            }
        },
        disable: |h| h.ejects_after_a_drop = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.any_switch_in {
            Some(_) => &["onAnySwitchIn"],
            None => &[],
        },
        disable: |h| h.any_switch_in = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.any_after_move {
            Some(_) => &["onAnyAfterMove"],
            None => &[],
        },
        disable: |h| h.any_after_move = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.any_after_mega {
            Some(_) => &["onAnyAfterMega"],
            None => &[],
        },
        disable: |h| h.any_after_mega = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.any_after_terastallization {
            Some(_) => &["onAnyAfterTerastallization"],
            None => &[],
        },
        disable: |h| h.any_after_terastallization = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.restores_lowered_stats {
                &["onUse"]
            } else {
                &[]
            }
        },
        disable: |h| h.restores_lowered_stats = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.heals_off_damage_dealt {
            Some(_) => &["onAfterMoveSecondarySelf"],
            None => &[],
        },
        disable: |h| h.heals_off_damage_dealt = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.boosts_absorbed_heals {
                &["onTryHeal"]
            } else {
                &[]
            }
        },
        disable: |h| h.boosts_absorbed_heals = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.reciprocates_infatuation {
                &["onAttract"]
            } else {
                &[]
            }
        },
        disable: |h| h.reciprocates_infatuation = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.recoil_berry {
            Some(_) => &["onDamagingHit"],
            None => &[],
        },
        disable: |h| h.recoil_berry = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.super_effective_heal {
            Some(_) => &["onTryEatItem"],
            None => &[],
        },
        disable: |h| h.super_effective_heal = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.on_hit {
            Some(_) => &["onHit"],
            None => &[],
        },
        disable: |h| h.on_hit = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.try_stat_change {
            Some(_) => &["onTryBoost"],
            None => &[],
        },
        disable: |h| h.try_stat_change = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.residual {
            Some(_) => &["onResidual"],
            None => &[],
        },
        disable: |h| h.residual = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.after_hit {
            Some(_) => &["onAfterMoveSecondary"],
            None => &[],
        },
        disable: |h| h.after_hit = None,
    },
    BehaviorComponent {
        // Gen 5+ lock at `onModifyMove`, Gen 4 at `onAfterMove`: the same lock, observed the
        // same way in the engine's model (DESIGN.md §31.1).
        source_callbacks: |h| match h.move_decided {
            Some(_) => &["onModifyMove", "onAfterMove"],
            None => &[],
        },
        disable: |h| h.move_decided = None,
    },
    BehaviorComponent {
        // A Primal Orb's switch-in handler is its `onSwitchIn` (the component below), every
        // other item's its `onStart`.
        source_callbacks: |h| match h.switch_in {
            Some(_) if h.primal_orb => &["onSwitchIn"],
            Some(_) => &["onStart"],
            None => &[],
        },
        disable: |h| h.switch_in = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.crit_ratio_boost > 0 {
                &["onModifyCritRatio"]
            } else {
                &[]
            }
        },
        disable: |h| h.crit_ratio_boost = 0,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.skips_charge {
                &["onChargeMove"]
            } else {
                &[]
            }
        },
        disable: |h| h.skips_charge = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.fractional_priority {
            Some(_) => &["onFractionalPriority"],
            None => &[],
        },
        disable: |h| h.fractional_priority = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.attack_boost {
            Some(_) => &["onModifyAtk"],
            None => &[],
        },
        disable: |h| h.attack_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.special_attack_boost {
            Some(_) => &["onModifySpA"],
            None => &[],
        },
        disable: |h| h.special_attack_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.defense_boost {
            Some(_) => &["onModifyDef"],
            None => &[],
        },
        disable: |h| h.defense_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.special_defense_boost {
            Some(_) => &["onModifySpD"],
            None => &[],
        },
        disable: |h| h.special_defense_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.speed_boost {
            Some(_) => &["onModifySpe"],
            None => &[],
        },
        disable: |h| h.speed_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.weight_modifier {
            Some(_) => &["onModifyWeight"],
            None => &[],
        },
        disable: |h| h.weight_modifier = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.flying_holder_takes_ground_neutrally {
                &["onEffectiveness"]
            } else {
                &[]
            }
        },
        disable: |h| h.flying_holder_takes_ground_neutrally = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.species_crit_boost {
            Some(_) => &["onModifyCritRatio"],
            None => &[],
        },
        disable: |h| h.species_crit_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.unevolved_defenses {
            Some(_) => &["onModifyDef", "onModifySpD"],
            None => &[],
        },
        disable: |h| h.unevolved_defenses = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.disables_status_moves {
                &["onDisableMove"]
            } else {
                &[]
            }
        },
        disable: |h| h.disables_status_moves = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.move_edit {
            Some(_) => &["onModifyMove"],
            None => &[],
        },
        disable: |h| h.move_edit = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.accuracy_boost {
            Some(_) => &["onSourceModifyAccuracy"],
            None => &[],
        },
        disable: |h| h.accuracy_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.evasion_boost {
            Some(_) => &["onModifyAccuracy"],
            None => &[],
        },
        disable: |h| h.evasion_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.negates_type_immunity {
                &["onNegateImmunity"]
            } else {
                &[]
            }
        },
        disable: |h| h.negates_type_immunity = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.shields_secondaries {
                &["onModifySecondaries"]
            } else {
                &[]
            }
        },
        disable: |h| h.shields_secondaries = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.weakening_berry {
            Some(_) => &["onSourceModifyDamage"],
            None => &[],
        },
        disable: |h| h.weakening_berry = None,
    },
    BehaviorComponent {
        // A healing berry's `onTryEatItem` is its `TryHeal` check.
        source_callbacks: |h| match h.eat_effect {
            Some(EatEffect::Heal(_) | EatEffect::SitrusHeal | EatEffect::ConfusionBerryHeal(_)) => {
                &["onEat", "onTryEatItem"]
            }
            Some(_) => &["onEat"],
            None => &[],
        },
        disable: |h| h.eat_effect = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.update {
            Some(_) => &["onUpdate"],
            None => &[],
        },
        disable: |h| h.update = None,
    },
    BehaviorComponent {
        // Gen 2 Berserk Gene's `onUpdate`, at the top of the turn as pokecrystal has it
        // (issues.md I220).
        source_callbacks: |h| match h.turn_start {
            Some(_) => &["onUpdate"],
            None => &[],
        },
        disable: |h| h.turn_start = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.gem {
            Some(_) => &["onSourceTryPrimaryHit"],
            None => &[],
        },
        disable: |h| h.gem = None,
    },
];
