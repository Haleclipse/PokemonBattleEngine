//! The move behavior components (`effects::BehaviorComponent`, DESIGN.md §25.1): which Showdown
//! callbacks each field of `MoveBehavior` stands for. A table.

use super::behavior::{Announcement, MoveBehavior, OwnType, PowerFormula, RandomPower};
use crate::effects::BehaviorComponent;

/// The move behavior components (`effects::BehaviorComponent`, DESIGN.md §25.1).
pub(super) const COMPONENTS: &[BehaviorComponent<MoveBehavior>] = &[
    BehaviorComponent {
        source_callbacks: |h| match h.two_turn {
            Some(_) => &["onTryMove"],
            None => &[],
        },
        disable: |h| h.two_turn = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.ally_heal {
            Some(_) => &["onTryHit", "onHit", "onTryMove"],
            None => &[],
        },
        disable: |h| h.ally_heal = None,
    },
    BehaviorComponent {
        source_callbacks: |h| if h.beat_up { &["onModifyMove"] } else { &[] },
        disable: |h| h.beat_up = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.category_by_estimate {
                &["onModifyMove"]
            } else {
                &[]
            }
        },
        disable: |h| h.category_by_estimate = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.category_by_stats {
                &["onModifyMove"]
            } else {
                &[]
            }
        },
        disable: |h| h.category_by_stats = false,
    },
    BehaviorComponent {
        // Genesis Supernova's `secondary.self.onHit` and the Max Moves' `self.onHit`: the
        // snapshot declares them as a `self` callback.
        source_callbacks: |h| {
            if h.z_terrain.is_some() || h.max_move_effect.is_some() {
                &["self:onHit"]
            } else {
                &[]
            }
        },
        disable: |h| {
            h.z_terrain = None;
            h.max_move_effect = None;
        },
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.tera_blast {
                &[
                    "basePowerCallback",
                    "onModifyMove",
                    "onModifyType",
                    "onPrepareHit",
                ]
            } else if h.tera_starstorm {
                &["onModifyMove", "onModifyType"]
            } else if h.pledge_combo {
                &["basePowerCallback", "onModifyMove", "onPrepareHit"]
            } else {
                &[]
            }
        },
        disable: |h| {
            h.tera_blast = false;
            h.tera_starstorm = false;
            h.pledge_combo = false;
        },
    },
    BehaviorComponent {
        source_callbacks: |h| if h.echoes { &["onTryMove"] } else { &[] },
        disable: |h| h.echoes = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.prioritizes_same_move {
                &["onTry"]
            } else {
                &[]
            }
        },
        disable: |h| h.prioritizes_same_move = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.type_animation {
            Some(true) => &["onPrepareHit"],
            _ => &[],
        },
        disable: |h| h.type_animation = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.announcement {
            Some(Announcement::Coins) => &["onHit"],
            Some(Announcement::TargetItem) => &["onTryHit"],
            Some(Announcement::Category) => &["onPrepareHit", "onHit", "onAfterSubDamage"],
            None => &[],
        },
        disable: |h| h.announcement = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.try_use {
            Some(_) => &["onTry"],
            None => &[],
        },
        disable: |h| h.try_use = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.self_disables {
                &["onDisableMove"]
            } else {
                &[]
            }
        },
        disable: |h| h.self_disables = false,
    },
    BehaviorComponent {
        // Gen 6-7 implement Toxic's sure hit as an `onPrepareHit` volatile; from Gen 8 Showdown
        // hard-codes it in the hit steps (`gen >= 8 && move.id === 'toxic'`), with no
        // callback. The generation's rule (`ConditionRules::typed_sure_hit`) decides, so the
        // component covers the callback but is never cleared.
        source_callbacks: |h| match h.sure_hit_user_type {
            Some(_) => &["onPrepareHit"],
            None => &[],
        },
        disable: |_| {},
    },
    BehaviorComponent {
        source_callbacks: |h| match h.damage_override {
            Some(_) => &["damageCallback"],
            None => &[],
        },
        disable: |h| h.damage_override = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.power_formula {
            // Gen 2-3 Fury Cutter also doubles in its own `onHit` (§15.18): the same chain.
            Some(PowerFormula::FuryCutter) => &["basePowerCallback", "onHit"],
            Some(_) => &["basePowerCallback"],
            None => &[],
        },
        disable: |h| h.power_formula = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.power_boost {
            Some(_) => &["onBasePower"],
            None => &[],
        },
        disable: |h| h.power_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.weather_accuracy {
            Some(_) => &["onModifyMove"],
            None => &[],
        },
        disable: |h| h.weather_accuracy = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.sun_doubles_boosts {
                &["onModifyMove"]
            } else {
                &[]
            }
        },
        disable: |h| h.sun_doubles_boosts = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.weather_heal {
            Some(_) => &["onHit"],
            None => &[],
        },
        disable: |h| h.weather_heal = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.target_rule {
            Some(_) => &["onTryHit"],
            None => &[],
        },
        disable: |h| h.target_rule = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.status_transfer {
                &["onTryHit"]
            } else {
                &[]
            }
        },
        disable: |h| h.status_transfer = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.cures_burn_after_move {
                &["onAfterMove"]
            } else {
                &[]
            }
        },
        disable: |h| h.cures_burn_after_move = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.cure_target {
            Some(_) => &["onHit"],
            None => &[],
        },
        disable: |h| h.cure_target = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.target_heal {
            Some(_) => &["onHit"],
            None => &[],
        },
        disable: |h| h.target_heal = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.on_hit_heal {
            Some(_) => &["onHit"],
            None => &[],
        },
        disable: |h| h.on_hit_heal = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.dynamax_only_try_hit {
                &["onTryHit"]
            } else {
                &[]
            }
        },
        disable: |h| h.dynamax_only_try_hit = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.typeless { &["onModifyMove"] } else { &[] }
        },
        disable: |h| h.typeless = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.effectiveness {
            Some(_) => &["onEffectiveness"],
            None => &[],
        },
        disable: |h| h.effectiveness = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.spares_target { &["onDamage"] } else { &[] }
        },
        disable: |h| h.spares_target = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.try_immunity {
            Some(_) => &["onTryImmunity"],
            None => &[],
        },
        disable: |h| h.try_immunity = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.misses_maxed_attack {
                &["onTryHit"]
            } else {
                &[]
            }
        },
        disable: |h| h.misses_maxed_attack = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.secondary_on_hit {
            Some(_) => &["secondary:onHit"],
            None => &[],
        },
        disable: |h| h.secondary_on_hit = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.own_type {
            Some(OwnType::UserSpecies(_) | OwnType::NaturalGift) => &["onModifyType"],
            Some(_) => &["onModifyType", "onModifyMove"],
            None => &[],
        },
        disable: |h| h.own_type = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.breaks_screens { &["onTryHit"] } else { &[] }
        },
        disable: |h| h.breaks_screens = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.terrain_priority {
            Some(_) => &["onModifyPriority"],
            None => &[],
        },
        disable: |h| h.terrain_priority = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.terrain_spread {
            Some(_) => &["onModifyMove"],
            None => &[],
        },
        disable: |h| h.terrain_spread = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.terrain_secondaries {
                &["onModifyMove"]
            } else {
                &[]
            }
        },
        disable: |h| h.terrain_secondaries = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.burns_item { &["onHit"] } else { &[] }
        },
        disable: |h| h.burns_item = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.steals_berry { &["onHit"] } else { &[] }
        },
        disable: |h| h.steals_berry = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.fling || h.natural_gift {
                &["onPrepareHit"]
            } else {
                &[]
            }
        },
        disable: |h| {
            h.fling = false;
            h.natural_gift = false;
        },
    },
    BehaviorComponent {
        source_callbacks: |h| match h.takes_item {
            Some(_) => &["onAfterHit"],
            None => &[],
        },
        disable: |h| h.takes_item = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.after_hit {
            Some(_) => &["onAfterHit", "onAfterSubDamage"],
            None => &[],
        },
        disable: |h| h.after_hit = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.hit_or_sub {
            Some(_) => &["onHit", "onAfterSubDamage"],
            None => &[],
        },
        disable: |h| h.hit_or_sub = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.binding_lock { &["onTryMove"] } else { &[] }
        },
        disable: |h| h.binding_lock = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.hit_traps {
            Some(_) => &["onHit"],
            None => &[],
        },
        disable: |h| h.hit_traps = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.turn_start_volatile {
            Some(_) => &["priorityChargeCallback", "beforeTurnCallback"],
            None => &[],
        },
        disable: |h| h.turn_start_volatile = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.lost_focus_stops {
                &["beforeMoveCallback"]
            } else {
                &[]
            }
        },
        disable: |h| h.lost_focus_stops = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.lost_focus_fails { &["onTry"] } else { &[] }
        },
        disable: |h| h.lost_focus_fails = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.ends_turn_start_volatile {
                &["onAfterMove"]
            } else {
                &[]
            }
        },
        disable: |h| h.ends_turn_start_volatile = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.strikes_back_at {
            Some(_) => &["onModifyTarget", "beforeTurnCallback"],
            None => &[],
        },
        disable: |h| h.strikes_back_at = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.rolling {
                &["onModifyMove", "onAfterMove"]
            } else {
                &[]
            }
        },
        disable: |h| h.rolling = false,
    },
    BehaviorComponent {
        source_callbacks: |h| if h.uproar { &["onTryHit"] } else { &[] },
        disable: |h| h.uproar = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.charge_fails_asleep {
                &["onPrepareHit"]
            } else {
                &[]
            }
        },
        disable: |h| h.charge_fails_asleep = false,
    },
    BehaviorComponent {
        source_callbacks: |h| if h.future_attack { &["onTry"] } else { &[] },
        disable: |h| h.future_attack = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.sky_drop {
                &["onModifyMove", "onTry", "onTryHit", "onHit", "onMoveFail"]
            } else {
                &[]
            }
        },
        disable: |h| h.sky_drop = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.rampage_lock_at_start {
                &["onMoveFail"]
            } else {
                &[]
            }
        },
        disable: |h| h.rampage_lock_at_start = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.imprison_needs_shared_move {
                &["onTryHit"]
            } else {
                &[]
            }
        },
        disable: |h| h.imprison_needs_shared_move = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.marks_pursuit {
                &["beforeTurnCallback"]
            } else {
                &[]
            }
        },
        disable: |h| h.marks_pursuit = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.sure_hit_on_switching {
                &["onModifyMove"]
            } else {
                &[]
            }
        },
        disable: |h| h.sure_hit_on_switching = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.needs_armed_trap {
                &["onTryMove"]
            } else {
                &[]
            }
        },
        disable: |h| h.needs_armed_trap = false,
    },
    // The move's `self` table's callbacks are declared as `self:<name>`.
    BehaviorComponent {
        source_callbacks: |h| {
            if h.self_clears_hazards {
                &["self:onHit"]
            } else {
                &[]
            }
        },
        disable: |h| h.self_clears_hazards = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.burns_up {
            Some(_) => &["onTryMove", "self:onHit"],
            None => &[],
        },
        disable: |h| h.burns_up = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.power_chance {
            Some(_) => &["onBasePower"],
            None => &[],
        },
        disable: |h| h.power_chance = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.random_power {
            Some(RandomPower::Magnitude) => &["onModifyMove", "onUseMoveMessage"],
            Some(RandomPower::Present) => &["onModifyMove"],
            None => &[],
        },
        disable: |h| h.random_power = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.status_pick_before_chance {
                &["onHit"]
            } else {
                &[]
            }
        },
        disable: |h| h.status_pick_before_chance = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.secondaries_need_user_species {
            Some(_) => &["onModifyMove"],
            None => &[],
        },
        disable: |h| h.secondaries_need_user_species = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.order_up {
                &["onAfterMoveSecondarySelf"]
            } else {
                &[]
            }
        },
        disable: |h| h.order_up = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.knock_out_boost {
            Some(_) => &["onAfterMoveSecondarySelf"],
            None => &[],
        },
        disable: |h| h.knock_out_boost = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.forme_toggle {
            Some(_) => &["onAfterMoveSecondarySelf"],
            None => &[],
        },
        disable: |h| h.forme_toggle = None,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.cures_target_status {
            Some(_) => &["onHit"],
            None => &[],
        },
        disable: |h| h.cures_target_status = None,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.ends_stockpile {
                &["onAfterMove"]
            } else {
                &[]
            }
        },
        disable: |h| h.ends_stockpile = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.clears_target_stages {
                &["onHit"]
            } else {
                &[]
            }
        },
        disable: |h| h.clears_target_stages = false,
    },
    BehaviorComponent {
        source_callbacks: |h| {
            if h.crash_damage { &["onMoveFail"] } else { &[] }
        },
        disable: |h| h.crash_damage = false,
    },
    BehaviorComponent {
        source_callbacks: |h| match h.self_damage_after_move {
            Some(_) => &["onAfterMove"],
            None => &[],
        },
        disable: |h| h.self_damage_after_move = None,
    },
];
