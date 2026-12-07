//! The ability behavior components (`effects::BehaviorComponent`, DESIGN.md §25.1): which
//! Showdown callbacks each field of `AbilityBehavior` stands for. A table.

use super::behavior::{AbilityBehavior, VolatileGuard};
use super::boosts::{
    AbilityBoost, BoostModifier, OffenseBoost, OffenseStats, SpeedBoost, SpeedWhen,
};
use super::forme::{SelfForme, SelfFormeRule};
use crate::effects::BehaviorComponent;

/// The ability behavior components (`effects::BehaviorComponent`, DESIGN.md §25.1).
pub(super) const COMPONENTS: &[BehaviorComponent<AbilityBehavior>] = &[
    BehaviorComponent {
        source_callbacks: |h| match h.accuracy_boost {
            Some(_) => &["onSourceModifyAccuracy"],
            None => &[],
        },
        disable: |h| h.accuracy_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match (h.evasion_boost, h.status_accuracy) {
            (None, None) => &[],
            _ => &["onModifyAccuracy"],
        },
        disable: |h| {
            h.evasion_boost = None;
            h.status_accuracy = None;
        },
    },
    BehaviorComponent {
        source_callbacks: |h| match h.ally_accuracy_boost {
            Some(_) => &["onAnyModifyAccuracy"],
            None => &[],
        },
        disable: |h| h.ally_accuracy_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.no_guard {
                &["onAnyInvulnerability", "onAnyAccuracy"]
            } else {
                &[]
            }
        },
        disable: |h| h.no_guard = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.damage_taken {
            Some(_) => &["onSourceModifyDamage"],
            None => &[],
        },
        disable: |h| h.damage_taken = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.foe_offense {
            Some(_) => &["onSourceModifyAtk", "onSourceModifySpA"],
            None => &[],
        },
        disable: |h| h.foe_offense = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.foe_base_power {
            Some(_) => &["onSourceBasePower"],
            None => &[],
        },
        disable: |h| h.foe_base_power = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.defense_boost {
            Some(_) => &["onModifyDef"],
            None => &[],
        },
        disable: |h| h.defense_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.halves_status_damage {
            Some(_) => &["onDamage"],
            None => &[],
        },
        disable: |h| h.halves_status_damage = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.weather_immunity {
            Some(_) => &["onImmunity"],
            None => &[],
        },
        disable: |h| h.weather_immunity = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.damage_boost {
            Some(_) => &["onModifyDamage"],
            None => &[],
        },
        disable: |h| h.damage_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.stab_modifier {
            Some(_) => &["onModifySTAB"],
            None => &[],
        },
        disable: |h| h.stab_modifier = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.base_power_boost {
            // Supreme Overlord's `onEnd` only hides its count (a silent `-end`).
            Some(AbilityBoost {
                modifier: BoostModifier::FallenAllies,
                ..
            }) => &["onBasePower", "onEnd"],
            Some(_) => &["onBasePower"],
            None => &[],
        },
        disable: |h| h.base_power_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.offense_boost {
            Some(OffenseBoost {
                stats: OffenseStats::Attack,
                ..
            }) => &["onModifyAtk"],
            Some(OffenseBoost {
                stats: OffenseStats::SpecialAttack,
                ..
            }) => &["onModifySpA"],
            Some(OffenseBoost {
                stats: OffenseStats::Both,
                ..
            }) => &["onModifyAtk", "onModifySpA"],
            None => &[],
        },
        disable: |h| h.offense_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.modify_type {
            Some(_) => &["onModifyType", "onModifyMove"],
            None => &[],
        },
        disable: |h| h.modify_type = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.type_change_boost {
                &["onBasePower"]
            } else {
                &[]
            }
        },
        disable: |h| h.type_change_boost = false,
    },
    BehaviorComponent {
        // Showdown's `onStart`, or an `onSwitchIn` (Neutralizing Gas; sorted by
        // `onSwitchInPriority`): either runs as the holder comes in.
        source_callbacks: |h| match h.switch_in {
            Some(_) => &["onStart", "onSwitchIn"],
            None => &[],
        },
        disable: |h| h.switch_in = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.illusion {
                &["onBeforeSwitchIn", "onEnd", "onFaint"]
            } else {
                &[]
            }
        },
        disable: |h| h.illusion = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.entry {
            Some(_) => &["onSwitchIn"],
            None => &[],
        },
        disable: |h| h.entry = None,
    },
    BehaviorComponent {
        // An absorbing ability's side effect belongs to its `onTryHit`.
        source_callbacks: |h| match (h.try_hit, h.absorb_reaction) {
            (None, None) => &[],
            _ => &["onTryHit"],
        },
        disable: |h| {
            h.try_hit = None;
            h.absorb_reaction = None;
        },
    },
    BehaviorComponent {
        // Magic Bounce declares `onTryHit` and `onAllyTryHitSide`; the reflection itself is the
        // hit gate's (`MovePipeline::reflect_move`, §42.8).
        source_callbacks: |h| {
            if h.magic_bounce {
                &["onTryHit", "onAllyTryHitSide"]
            } else {
                &[]
            }
        },
        disable: |h| h.magic_bounce = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.try_set_status {
            Some(_) => &["onSetStatus"],
            None => &[],
        },
        disable: |h| h.try_set_status = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.blocks_statuses.is_empty() {
                &[]
            } else {
                &["onSetStatus"]
            }
        },
        disable: |h| h.blocks_statuses = &[],
    },
    BehaviorComponent {
        source_callbacks: |h| match h.status_immunity {
            Some(_) => &["onImmunity"],
            None => &[],
        },
        disable: |h| h.status_immunity = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.update {
            Some(_) => &["onUpdate"],
            None => &[],
        },
        disable: |h| h.update = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.any_switch_in {
            Some(_) => &["onAnySwitchIn"],
            None => &[],
        },
        disable: |h| h.any_switch_in = None,
    },
    BehaviorComponent {
        // The raises it keeps live in the ability's state, which `End` (a new ability, leaving
        // the field) starts over: Opportunist's `onEnd`.
        source_callbacks: |h| match h.foe_after_boost {
            Some(_) => &["onFoeAfterBoost", "onEnd"],
            None => &[],
        },
        disable: |h| h.foe_after_boost = None,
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
        source_callbacks: |h| match h.after_terastallization {
            Some(_) => &["onAfterTerastallization"],
            None => &[],
        },
        disable: |h| h.after_terastallization = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.blocks_priority_moves {
                &["onFoeTryMove"]
            } else {
                &[]
            }
        },
        disable: |h| h.blocks_priority_moves = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.announces_blocked_confusion {
                &["onHit"]
            } else {
                &[]
            }
        },
        disable: |h| h.announces_blocked_confusion = false,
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
            Some(_) => &["onModifyAtk"],
            None => &[],
        },
        disable: |h| h.modify_offense = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.base_power {
            Some(_) => &["onBasePower"],
            None => &[],
        },
        disable: |h| h.base_power = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.ally_base_power {
            Some(_) => &["onAllyBasePower"],
            None => &[],
        },
        disable: |h| h.ally_base_power = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.team_base_power {
            Some(_) => &["onAllyBasePower"],
            None => &[],
        },
        disable: |h| h.team_base_power = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.aura {
            Some(_) => &["onAnyBasePower", "onStart"],
            None => &[],
        },
        disable: |h| h.aura = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.aura_break {
                &["onAnyTryPrimaryHit", "onStart"]
            } else {
                &[]
            }
        },
        disable: |h| h.aura_break = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.ruin {
            Some(crate::state::Stat::Attack) => &["onAnyModifyAtk", "onStart"],
            Some(crate::state::Stat::Defense) => &["onAnyModifyDef", "onStart"],
            Some(crate::state::Stat::SpecialAttack) => &["onAnyModifySpA", "onStart"],
            Some(crate::state::Stat::SpecialDefense) => &["onAnyModifySpD", "onStart"],
            _ => &[],
        },
        disable: |h| h.ruin = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.ally_damage_modifier {
            Some(_) => &["onAnyModifyDamage"],
            None => &[],
        },
        disable: |h| h.ally_damage_modifier = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.damaging_hit_reaction {
            Some(_) => &["onDamagingHit"],
            None => &[],
        },
        disable: |h| h.damaging_hit_reaction = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.damage_resolution {
            Some(_) => &["onDamage"],
            None => &[],
        },
        disable: |h| h.damage_resolution = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.modify_stat_change {
            Some(_) => &["onChangeBoost"],
            None => &[],
        },
        disable: |h| h.modify_stat_change = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.doubles_read_stages {
                &["onModifyBoost"]
            } else {
                &[]
            }
        },
        disable: |h| h.doubles_read_stages = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.weight_modifier {
            Some(_) => &["onModifyWeight"],
            None => &[],
        },
        disable: |h| h.weight_modifier = None,
    },
    BehaviorComponent {
        source_callbacks: |h| if h.blocks_recoil { &["onDamage"] } else { &[] },
        disable: |h| h.blocks_recoil = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.unaware {
                &["onAnyModifyBoost"]
            } else {
                &[]
            }
        },
        disable: |h| h.unaware = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.move_edit {
            Some(_) => &["onModifyMove"],
            None => &[],
        },
        disable: |h| h.move_edit = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.parental_bond {
                &["onPrepareHit", "onSourceModifySecondaries"]
            } else {
                &[]
            }
        },
        disable: |h| h.parental_bond = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.choice_lock {
                &[
                    "onStart",
                    "onModifyMove",
                    "onBeforeMove",
                    "onDisableMove",
                    "onEnd",
                ]
            } else {
                &[]
            }
        },
        disable: |h| h.choice_lock = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.try_stat_change {
            Some(_) => &["onTryBoost"],
            None => &[],
        },
        disable: |h| h.try_stat_change = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.reflects_stat_drops {
                &["onTryBoost"]
            } else {
                &[]
            }
        },
        disable: |h| h.reflects_stat_drops = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.blocks_volatiles.is_empty() {
                &[]
            } else {
                &["onTryAddVolatile"]
            }
        },
        disable: |h| h.blocks_volatiles = &[],
    },
    BehaviorComponent {
        source_callbacks: |h| match h.flinch_boost {
            Some(_) => &["onFlinch"],
            None => &[],
        },
        disable: |h| h.flinch_boost = None,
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
        source_callbacks: |h| match h.hit_reaction {
            Some(_) => &["onDamagingHit"],
            None => &[],
        },
        disable: |h| h.hit_reaction = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.dealt_hit_status {
            Some(_) => &["onSourceDamagingHit"],
            None => &[],
        },
        disable: |h| h.dealt_hit_status = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.redirect_type {
            // Gen 3 Lightning Rod: `onFoeRedirectTarget` (`ConditionRules::
            // redirect_ability_foes_only`, `redirect_reads_dex_type`).
            Some(_) => &["onAnyRedirectTarget", "onFoeRedirectTarget"],
            None => &[],
        },
        disable: |h| h.redirect_type = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.contact_status {
            Some(_) => &["onDamagingHit"],
            None => &[],
        },
        disable: |h| h.contact_status = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.residual {
            Some(_) => &["onResidual"],
            None => &[],
        },
        disable: |h| h.residual = None,
    },
    BehaviorComponent {
        // `onCheckShow` is Natural Cure's client-display bookkeeping, no battle semantics.
        source_callbacks: |h| match h.switch_out {
            Some(_) => &["onSwitchOut", "onCheckShow"],
            None => &[],
        },
        disable: |h| h.switch_out = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.blocks_drag_out {
                &["onDragOut"]
            } else {
                &[]
            }
        },
        disable: |h| h.blocks_drag_out = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.secondary_chance_multiplier {
            Some(_) => &["onModifyMove"],
            None => &[],
        },
        disable: |h| h.secondary_chance_multiplier = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.infiltrates {
                &["onModifyMove"]
            } else {
                &[]
            }
        },
        disable: |h| h.infiltrates = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.quark_drive {
                &["onStart", "onTerrainChange", "onEnd"]
            } else {
                &[]
            }
        },
        disable: |h| h.quark_drive = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.speed_boost {
            // Slow Start's `onEnd` only announces the end (`-end`, silent when called back).
            Some(SpeedBoost {
                when: SpeedWhen::SlowStart,
                ..
            }) => &["onModifySpe", "onEnd"],
            Some(_) => &["onModifySpe"],
            None => &[],
        },
        disable: |h| h.speed_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.suppresses_weather {
                &["onSwitchIn", "onStart", "onEnd"]
            } else {
                &[]
            }
        },
        disable: |h| h.suppresses_weather = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.weather_reactions.is_empty() {
                &[]
            } else {
                &["onWeather"]
            }
        },
        disable: |h| h.weather_reactions = &[],
    },
    BehaviorComponent {
        source_callbacks: |h| match h.forecast {
            Some(_) => &["onStart", "onWeatherChange"],
            None => &[],
        },
        disable: |h| h.forecast = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.mimicry {
                &["onStart", "onTerrainChange"]
            } else {
                &[]
            }
        },
        disable: |h| h.mimicry = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.flower_gift {
                &[
                    "onAllyModifyAtk",
                    "onAllyModifySpD",
                    "onStart",
                    "onWeatherChange",
                ]
            } else {
                &[]
            }
        },
        disable: |h| h.flower_gift = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.strong_weather {
            Some(_) => &["onStart", "onAnySetWeather", "onEnd"],
            None => &[],
        },
        disable: |h| h.strong_weather = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.traps_foes {
            Some(_) => &["onFoeTrapPokemon", "onFoeMaybeTrapPokemon"],
            None => &[],
        },
        disable: |h| h.traps_foes = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.traps_any {
            Some(_) => &["onAnyTrapPokemon", "onAnyMaybeTrapPokemon"],
            None => &[],
        },
        disable: |h| h.traps_any = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.damp {
                &["onAnyTryMove", "onAnyDamage"]
            } else {
                &[]
            }
        },
        disable: |h| h.damp = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.protosynthesis {
                &["onStart", "onWeatherChange", "onEnd"]
            } else {
                &[]
            }
        },
        disable: |h| h.protosynthesis = false,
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
            if h.blocks_critical_hit {
                &["onCriticalHit"]
            } else {
                &[]
            }
        },
        disable: |h| h.blocks_critical_hit = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.ohko_immune { &["onTryHit"] } else { &[] }
        },
        disable: |h| h.ohko_immune = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.fractional_priority {
            Some(_) => &["onFractionalPriority"],
            None => &[],
        },
        disable: |h| h.fractional_priority = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.modify_priority {
            Some(_) => &["onModifyPriority"],
            None => &[],
        },
        disable: |h| h.modify_priority = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.any_after_set_status {
            Some(_) => &["onAnyAfterSetStatus"],
            None => &[],
        },
        disable: |h| h.any_after_set_status = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.after_boost {
            Some(_) => &["onAfterBoost"],
            None => &[],
        },
        disable: |h| h.after_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.after_each_boost {
            Some(_) => &["onAfterEachBoost"],
            None => &[],
        },
        disable: |h| h.after_each_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.any_faint {
            Some(_) => &["onAnyFaint"],
            None => &[],
        },
        disable: |h| h.any_faint = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.trace {
                &["onStart", "onUpdate"]
            } else {
                &[]
            }
        },
        disable: |h| h.trace = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.ally_faint {
            Some(_) => &["onAllyFaint"],
            None => &[],
        },
        disable: |h| h.ally_faint = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.source_after_faint {
            Some(_) => &["onSourceAfterFaint"],
            None => &[],
        },
        disable: |h| h.source_after_faint = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.side_condition_start {
            Some(_) => &["onSideConditionStart"],
            None => &[],
        },
        disable: |h| h.side_condition_start = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.ally_try_hit_side {
            Some(_) => &["onAllyTryHitSide"],
            None => &[],
        },
        disable: |h| h.ally_try_hit_side = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.on_hit {
            Some(_) => &["onHit"],
            None => &[],
        },
        disable: |h| h.on_hit = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.after_sub_damage {
            Some(_) => &["onAfterSubDamage"],
            None => &[],
        },
        disable: |h| h.after_sub_damage = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.ends_volatile {
            Some(_) => &["onEnd"],
            None => &[],
        },
        disable: |h| h.ends_volatile = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.suppresses_own_item {
                &["onStart"]
            } else {
                &[]
            }
        },
        disable: |h| h.suppresses_own_item = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.sticky_hold { &["onTakeItem"] } else { &[] }
        },
        disable: |h| h.sticky_hold = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.keeps_item { &["onTakeItem"] } else { &[] }
        },
        disable: |h| h.keeps_item = false,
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
            if h.magician {
                &["onAfterMoveSecondarySelf"]
            } else {
                &[]
            }
        },
        disable: |h| h.magician = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.symbiosis {
                &["onAllyAfterUseItem"]
            } else {
                &[]
            }
        },
        disable: |h| h.symbiosis = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.pickpocket {
                &["onAfterMoveSecondary"]
            } else {
                &[]
            }
        },
        disable: |h| h.pickpocket = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.unburden {
                &["onAfterUseItem", "onTakeItem", "onEnd"]
            } else {
                &[]
            }
        },
        disable: |h| h.unburden = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.try_boost_first {
            Some(_) => &["onTryBoost"],
            None => &[],
        },
        disable: |h| h.try_boost_first = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.source_try_heal {
            Some(_) => &["onSourceTryHeal"],
            None => &[],
        },
        disable: |h| h.source_try_heal = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.emergency_exit {
                &["onEmergencyExit"]
            } else {
                &[]
            }
        },
        disable: |h| h.emergency_exit = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.crit_against_poisoned {
                &["onModifyCritRatio"]
            } else {
                &[]
            }
        },
        disable: |h| h.crit_against_poisoned = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.ally_try_set_status {
            Some(_) => &["onAllySetStatus"],
            None => &[],
        },
        disable: |h| h.ally_try_set_status = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.ally_try_stat_change {
            Some(_) => &["onAllyTryBoost"],
            None => &[],
        },
        disable: |h| h.ally_try_stat_change = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.volatile_guard {
            Some(VolatileGuard { allies: true, .. }) => &["onAllyTryAddVolatile"],
            Some(_) => &["onTryAddVolatile"],
            None => &[],
        },
        disable: |h| h.volatile_guard = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.counts_as_asleep {
                &["onStart"]
            } else {
                &[]
            }
        },
        disable: |h| h.counts_as_asleep = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.unnerve {
                &["onFoeTryEatItem", "onEnd"]
            } else {
                &[]
            }
        },
        disable: |h| h.unnerve = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.neutralizing_gas { &["onEnd"] } else { &[] }
        },
        disable: |h| h.neutralizing_gas = false,
    },
    BehaviorComponent {
        source_callbacks: |h| if h.pressure { &["onDeductPP"] } else { &[] },
        disable: |h| h.pressure = false,
    },
    BehaviorComponent {
        source_callbacks: |h| if h.truant { &["onBeforeMove"] } else { &[] },
        disable: |h| h.truant = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.gluttony {
                &["onStart", "onDamage"]
            } else {
                &[]
            }
        },
        disable: |h| h.gluttony = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.ripen {
                &[
                    "onEatItem",
                    "onSourceModifyDamage",
                    "onTryEatItem",
                    "onTryHeal",
                ]
            } else {
                &[]
            }
        },
        disable: |h| h.ripen = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.eaten_berry_heal {
            Some(_) => &["onEatItem"],
            None => &[],
        },
        disable: |h| h.eaten_berry_heal = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.chews_the_cud { &["onEatItem"] } else { &[] }
        },
        disable: |h| h.chews_the_cud = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.half_hp_boosts {
            Some(_) => &["onAfterMoveSecondary", "onDamage", "onTryEatItem"],
            None => &[],
        },
        disable: |h| h.half_hp_boosts = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.retypes_before_hit {
                &["onPrepareHit"]
            } else {
                &[]
            }
        },
        disable: |h| h.retypes_before_hit = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.retypes_after_move {
                &["onAfterMoveSecondary"]
            } else {
                &[]
            }
        },
        disable: |h| h.retypes_after_move = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.before_move_stance {
            Some(_) => &["onBeforeMove"],
            None => &[],
        },
        disable: |h| h.before_move_stance = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.move_stance {
            Some(_) => &["onModifyMove"],
            None => &[],
        },
        disable: |h| h.move_stance = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.self_forme {
            Some(SelfForme {
                rule: SelfFormeRule::ZenMode { .. },
                ..
            }) => &["onStart", "onResidual", "onEnd"],
            Some(_) => &["onStart", "onResidual"],
            None => &[],
        },
        disable: |h| {
            h.self_forme = None;
            h.residual = None;
        },
    },
    BehaviorComponent {
        source_callbacks: |h| match h.absorbing {
            Some(_) => &["onDamage", "onCriticalHit", "onEffectiveness", "onUpdate"],
            None => &[],
        },
        disable: |h| {
            h.absorbing = None;
            h.update = None;
        },
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.gulp_missile {
                &["onDamagingHit", "onSourceTryPrimaryHit"]
            } else {
                &[]
            }
        },
        disable: |h| {
            h.gulp_missile = false;
            h.source_try_primary_hit = None;
        },
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.battle_bond {
                &["onSourceAfterFaint", "onModifyMove"]
            } else {
                &[]
            }
        },
        disable: |h| h.battle_bond = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.weather_change {
            Some(_) => &["onWeatherChange"],
            None => &[],
        },
        disable: |h| h.weather_change = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.commander {
                &["onAnySwitchIn", "onStart", "onUpdate"]
            } else {
                &[]
            }
        },
        disable: |h| {
            h.commander = false;
            h.update = None;
        },
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.zero_to_hero {
                &["onSwitchIn", "onSwitchOut"]
            } else {
                &[]
            }
        },
        disable: |h| h.zero_to_hero = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.in_forme_blocks {
            Some(_) => &["onSetStatus", "onTryAddVolatile"],
            None => &[],
        },
        disable: |h| h.in_forme_blocks = None,
    },
];
