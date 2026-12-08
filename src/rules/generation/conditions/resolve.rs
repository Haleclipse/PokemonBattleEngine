//! A generation's `ConditionRules` (`resolve`).

use crate::dex::PokemonType;
use crate::ids::{AbilityId, MoveId, SpeciesId};
use crate::rules::generation::Fraction;
use crate::rules::generation::two_turn::DamageBonusStage;
use crate::rules::retaliation::GEN2_NO_LAST_MOVE;
use crate::rules::{
    BerryRules, CurseRules, DefogRules, FaintBondRules, FieldRules, FuryCutterRules,
    FutureAttackRules, IdentifyRules, ItemTransferRules, LockOnRules, PpRules, RageRules,
    RampageRules, RetaliationRules, ScreenRules, SelfFaintRules, SideProtectionRules,
    SwitchingRules, TerrainRules, TruantRules, UproarRules,
};
use crate::spec::Generation;

use super::abilities::{AbilityChangeRules, FormeRules, StartNewAbility};
use super::calls::{CallRules, MeFirstBoost, MirrorMoveSource, MirrorTables, PressurePaidFrom};
use super::rules::{
    AnySwitchInReach, BellyDrumRule, ConditionRules, DurationAdjust, FlashFireRules, HazeRules,
    HealAmount, LifeOrbSpares, LiquidOozeRules, ProtectStallRules, RechargeCheck, ShellBellCount,
    StockpileRule, SwitchInOrder, TeamCureRules, TimedDuration, TimedVolatileRules, TypedSureHit,
    WeatherHealRules,
};
use super::typing::{Camouflage, Conversion, PlateRules, TransformRules, TypeLock, TypeRules};
use super::{abilities, visibility};

/// The generation's conditions, abilities and items in battle.
pub(in crate::rules::generation) fn resolve(generation: Generation) -> ConditionRules {
    ConditionRules {
        // Gen 2 overrides `moveHit` with `Math.round`; Gen 1 and 3-4 floor.
        heal_rounds_half_up: generation == Generation::Gen2 || generation >= Generation::Gen5,
        heal_fails_255_short: generation == Generation::Gen1,
        stockpile: match generation {
            Generation::Gen1 | Generation::Gen2 | Generation::Gen3 => StockpileRule::NoStages,
            Generation::Gen4 | Generation::Gen5 | Generation::Gen6 => StockpileRule::StagesByLayer,
            _ => StockpileRule::StagesAsChanged,
        },
        swallow_nothing_not_fail: generation >= Generation::Gen8,
        snatched_swallow_skips_stockpile: generation >= Generation::Gen5,
        focus_energy_stages: match generation {
            Generation::Gen1 => 0,
            Generation::Gen2 => 1,
            _ => 2,
        },
        psych_up_copies_crit_volatiles: generation >= Generation::Gen6,
        haze: HazeRules::for_generation(generation),
        charge_ends_after_any_move: generation <= Generation::Gen8,
        acupressure_fails_behind_substitute: generation == Generation::Gen4,
        moody_draws_accuracy_evasion: matches!(
            generation,
            Generation::Gen5 | Generation::Gen6 | Generation::Gen7
        ),
        team_cure: TeamCureRules::for_generation(generation),
        bench_abilities_ignored: generation >= Generation::Gen5,
        pressure_shown_to_foes: generation >= Generation::Gen4,
        bench_items_ignored: generation >= Generation::Gen5,
        breakable: abilities::breakable(generation),
        fail_role_play: abilities::fail_role_play(generation),
        fail_skill_swap: abilities::fail_skill_swap(generation),
        no_transform: abilities::no_transform(generation),
        forme: FormeRules {
            battle_bond_becomes_ash_greninja: generation <= Generation::Gen8,
            disguise_costs_hp: generation >= Generation::Gen8,
            disguise_delays_rolling: generation == Generation::Gen7,
            regressing_abilities: match generation {
                Generation::Gen7 => &[
                    AbilityId::POWER_CONSTRUCT,
                    AbilityId::BATTLE_BOND,
                    AbilityId::DISGUISE,
                ],
                Generation::Gen8 => &[
                    AbilityId::POWER_CONSTRUCT,
                    AbilityId::BATTLE_BOND,
                    AbilityId::DISGUISE,
                ],
                Generation::Gen9 => &[AbilityId::POWER_CONSTRUCT],
                _ => &[],
            },
            resets_autotomize: generation >= Generation::Gen6,
        },
        no_entrain: abilities::no_entrain(generation),
        no_receiver: abilities::no_receiver(generation),
        no_trace: abilities::no_trace(generation),
        ability_change: AbilityChangeRules {
            start_new: match generation {
                Generation::Gen1 | Generation::Gen2 | Generation::Gen3 => StartNewAbility::Never,
                Generation::Gen4 => StartNewAbility::Unannounced,
                _ => StartNewAbility::AtOnce,
            },
            skill_swap_same_fails: generation == Generation::Gen5,
            role_play_same_fails: generation >= Generation::Gen5,
        },
        calls: CallRules {
            // Gen 1 (`useMove`): the called move becomes the user's last move.
            called_sets_last_move: generation == Generation::Gen1,
            // Gen 2's clearing list is `ConditionRules::moves_leaving_no_last_move`
            // (main's R-M8-45); a called move never writes the last move at all.
            // Gen 2 and Gen 4: Metronome cannot draw a move the user knows.
            metronome_excludes_known: matches!(generation, Generation::Gen2 | Generation::Gen4),
            // Gen 2: Mirror Move takes the foe's last move; Gen 3-4 the last move that
            // attacked the user (whose user still knows it); Gen 5+ the target's.
            mirror_move: match generation {
                Generation::Gen1 => MirrorMoveSource::Gen1FoeLastMove,
                Generation::Gen2 => MirrorMoveSource::Gen2FoeLastMove,
                Generation::Gen3 | Generation::Gen4 => MirrorMoveSource::LastAttacker,
                _ => MirrorMoveSource::TargetLastMove,
            },
            mirror_tables: MirrorTables::default(),
            filters_gravity_and_heal_block: generation == Generation::Gen4,
            copycat_idle_without_move: generation != Generation::Gen5,
            magic_coat_ends_on_reflection: matches!(
                generation,
                Generation::Gen3 | Generation::Gen4
            ),
            hiding_first_stops_side_reflection: generation >= Generation::Gen6,
            hiding_holder_stops_reflection: generation >= Generation::Gen5,
            taker_pays_pressure: match generation {
                Generation::Gen3 => Some(PressurePaidFrom::TheTakingMove),
                Generation::Gen4 => Some(PressurePaidFrom::TheChosenMove),
                _ => None,
            },
            caller_selects_the_called_move: generation == Generation::Gen1,
            snatch_exists: (Generation::Gen3..=Generation::Gen7).contains(&generation),
            snatch_takes_a_snatched_move: matches!(generation, Generation::Gen3 | Generation::Gen4),
            snatch_before_try: generation == Generation::Gen3,
            ally_switch_consecutive_chance: generation == Generation::Gen9,
            encore_overrides_a_called_lock: generation >= Generation::Gen4,
            pledge_combines: generation >= Generation::Gen5,
            pledge_turns: 4,
            water_pledge_doubles_secondaries: generation >= Generation::Gen5,
            mimic_refuses_a_known_move: generation >= Generation::Gen2,
            mimic_draws_from_the_slots: generation == Generation::Gen1,
            mimic_fails_when_transformed: generation >= Generation::Gen2,
            transformed_caller_restores_own_pp: generation == Generation::Gen1,
            mimic_keeps_the_slot_pp: generation == Generation::Gen1,
            mimic_pp_capped: (Generation::Gen2..=Generation::Gen4).contains(&generation),
            mimic_fails_behind_substitute: (Generation::Gen2..=Generation::Gen4)
                .contains(&generation),
            sketch_always_fails: generation == Generation::Gen2,
            me_first_counts_as_an_attack: generation >= Generation::Gen5,
            me_first_boost: match generation {
                Generation::Gen4 => Some(MeFirstBoost::DamagePhase2),
                Generation::Gen5 | Generation::Gen6 | Generation::Gen7 => {
                    Some(MeFirstBoost::BasePower)
                }
                _ => None,
            },
            nature_power: match generation {
                Generation::Gen3 => Some(MoveId::SWIFT),
                Generation::Gen4 => Some(MoveId::TRI_ATTACK),
                Generation::Gen5 => Some(MoveId::EARTHQUAKE),
                _ => None,
            },
            // Gen 3: a Sleep Talk draw that lands on a move with no PP left is `cant nopp`.
            sleep_talk_names_depleted: generation == Generation::Gen3,
            // Gen 4: Sleep Talk fails under a Choice lock or an Encore.
            sleep_talk_fails_locked: matches!(generation, Generation::Gen3 | Generation::Gen4),
            // Gen 4: the last move Copycat reads is the outermost move of the action
            // (`activeMove = oldActiveMove`); later the innermost.
            copycat_reads_outermost: generation <= Generation::Gen4,
        },
        transform: TransformRules {
            fails_into_transformed: generation >= Generation::Gen2,
            fails_when_transformed: generation >= Generation::Gen5,
            fails_behind_substitute: generation >= Generation::Gen5,
            max_pp_capped: generation >= Generation::Gen5,
            copies_hidden_power: matches!(
                generation,
                Generation::Gen2 | Generation::Gen3 | Generation::Gen4
            ),
            copies_ability: generation >= Generation::Gen3,
            starts_different_ability: generation >= Generation::Gen5,
            clears_announcements: generation == Generation::Gen4,
            copies_crit_volatiles: generation >= Generation::Gen6,
            copies_autotomize: generation >= Generation::Gen6,
            ends_disable: matches!(generation, Generation::Gen3 | Generation::Gen4),
        },
        plate: PlateRules {
            switch_in_forme: matches!(generation, Generation::Gen4),
            before_switch_in_normal: matches!(generation, Generation::Gen4),
        },
        type_change: TypeRules {
            lock: match generation {
                Generation::Gen1 | Generation::Gen2 | Generation::Gen3 => TypeLock::None,
                Generation::Gen4 => TypeLock::MultitypeHolder,
                _ => TypeLock::Species(&[SpeciesId::ARCEUS.dex, SpeciesId::SILVALLY.dex]),
            },
            // The `arceus` / `silvally` conditions' `this.gen >= 8` guard, negated: before
            // Gen 8 a holder without its ability is Normal regardless of its species.
            without_ability_becomes_normal: matches!(
                generation,
                Generation::Gen5 | Generation::Gen6 | Generation::Gen7
            ),
            empty_becomes: if generation >= Generation::Gen5 {
                PokemonType::Normal
            } else {
                PokemonType::Typeless
            },
            soak_fails_if_same: generation >= Generation::Gen6,
            camouflage: match generation {
                Generation::Gen1 | Generation::Gen2 | Generation::Gen3 | Generation::Gen4 => {
                    Camouflage::Normal
                }
                Generation::Gen5 => Camouflage::Ground,
                _ => Camouflage::ByTerrain,
            },
            conversion: match generation {
                Generation::Gen1 => Conversion::CopyTarget,
                Generation::Gen2 => Conversion::RandomMoveType {
                    skips_conversion: false,
                    typeless_counts: false,
                },
                Generation::Gen3 => Conversion::RandomMoveType {
                    skips_conversion: false,
                    typeless_counts: true,
                },
                Generation::Gen4 => Conversion::RandomMoveType {
                    skips_conversion: true,
                    typeless_counts: true,
                },
                Generation::Gen5 => Conversion::RandomMoveType {
                    skips_conversion: true,
                    typeless_counts: false,
                },
                _ => Conversion::FirstSlot,
            },
            conversion2_reads_last_move: generation == Generation::Gen2,
            conversion2_skips_own_types: generation >= Generation::Gen4,
            conversion2_struggle_as_normal: generation <= Generation::Gen4,
            protean_once_per_entry: generation >= Generation::Gen9,
        },
        mold_breaker_spares_user: generation >= Generation::Gen8,
        cant_suppress: abilities::cant_suppress(generation),
        liquid_ooze: LiquidOozeRules::for_generation(generation),
        flash_fire: FlashFireRules::for_generation(generation),
        minimize_sure_hit: generation >= Generation::Gen6,
        rest_sleep_turns: if generation == Generation::Gen1 { 2 } else { 3 },
        rest_renews_sleep: generation == Generation::Gen2,
        leaf_guard_spares_rest: generation == Generation::Gen4,
        minimize_bonus: match generation {
            Generation::Gen2 => DamageBonusStage::AfterRandom,
            Generation::Gen3 | Generation::Gen4 => DamageBonusStage::BasePower,
            _ => DamageBonusStage::FinalDamage,
        },
        switch_in_order: if generation <= Generation::Gen4 {
            SwitchInOrder::EachInTurn
        } else {
            SwitchInOrder::ByPriority
        },
        belly_drum: if generation == Generation::Gen2 {
            BellyDrumRule::ClimbUnderCap
        } else {
            BellyDrumRule::Maximize
        },
        substitute_honors_infiltrates: generation >= Generation::Gen6,
        substitute_hp_divisor: 4,
        substitute_gen1: generation == Generation::Gen1,
        confusion_secondary_through_substitute: generation == Generation::Gen1,
        stealth_rock_hp_divisor: 8,
        hazards_stop_at_knock_out: generation >= Generation::Gen5,
        spikes_damage_24ths: [3, 4, 6],
        spikes_max_layers: if generation <= Generation::Gen2 { 1 } else { 3 },
        toxic_spikes_max_layers: 2,
        sticky_web_drop_from_foe_lead: generation >= Generation::Gen9,
        leftovers_hp_divisor: 16,
        focus_band_chance: if generation <= Generation::Gen2 {
            Fraction::new(30, 256)
        } else {
            Fraction::new(1, 10)
        },
        focus_band_lasts_the_move: matches!(generation, Generation::Gen3 | Generation::Gen4),
        leech_seed_hp_divisor: if generation == Generation::Gen1 {
            16
        } else {
            8
        },
        leech_seed_gen1: generation == Generation::Gen1,
        after_own_action_reads_the_target: generation == Generation::Gen1,
        weather_heal: match generation {
            Generation::Gen1 | Generation::Gen2 => WeatherHealRules {
                boosted: HealAmount::Full,
                weakened: HealAmount::Fraction(Fraction::new(1, 4)),
                normal: HealAmount::Fraction(Fraction::new(1, 2)),
            },
            Generation::Gen3 | Generation::Gen4 => WeatherHealRules {
                boosted: HealAmount::Fraction(Fraction::new(2, 3)),
                weakened: HealAmount::Fraction(Fraction::new(1, 4)),
                normal: HealAmount::Fraction(Fraction::new(1, 2)),
            },
            _ => WeatherHealRules {
                boosted: HealAmount::Modify(2732),
                weakened: HealAmount::Modify(1024),
                normal: HealAmount::Modify(2048),
            },
        },
        must_recharge_turns: if generation == Generation::Gen1 {
            None
        } else {
            Some(2)
        },
        recharge_skipped_on_knock_out: generation == Generation::Gen1,
        // Gen 5+: fixed with an adjustment; Gen 4 rolls (Taunt 3-5 without adjustment,
        // Encore 4-8, Disable 4-7 then +1 when the target does not move again); Gen 3: Taunt
        // 2, Encore 3-6, Disable 2-5. Gen 1-2 share Gen 3's until a scenario covers them.
        taunt: match generation {
            g if g >= Generation::Gen5 => TimedVolatileRules {
                duration: TimedDuration::Fixed(3),
                adjust: DurationAdjust::PlusIfActedAndSettled,
            },
            Generation::Gen4 => TimedVolatileRules {
                duration: TimedDuration::Rolled { min: 3, max: 5 },
                adjust: DurationAdjust::None,
            },
            _ => TimedVolatileRules {
                duration: TimedDuration::Fixed(2),
                adjust: DurationAdjust::None,
            },
        },
        encore: TimedVolatileRules {
            duration: match generation {
                g if g >= Generation::Gen5 => TimedDuration::Fixed(3),
                Generation::Gen4 => TimedDuration::Rolled { min: 4, max: 8 },
                _ => TimedDuration::Rolled { min: 3, max: 6 },
            },
            // Gen 2's `onStart` override drops the +1 (Showdown gen2 `encore`).
            adjust: if generation == Generation::Gen2 {
                DurationAdjust::None
            } else {
                DurationAdjust::PlusIfWontMove
            },
        },
        disable: match generation {
            g if g >= Generation::Gen5 => TimedVolatileRules {
                duration: TimedDuration::Fixed(5),
                adjust: DurationAdjust::MinusIfWillMove,
            },
            Generation::Gen4 => TimedVolatileRules {
                duration: TimedDuration::Rolled { min: 4, max: 7 },
                adjust: DurationAdjust::PlusIfWontMove,
            },
            _ => TimedVolatileRules {
                duration: TimedDuration::Rolled { min: 2, max: 5 },
                adjust: DurationAdjust::PlusIfWontMove,
            },
        },
        two_turn_move_turns: 2,
        bind_turns_min: if generation >= Generation::Gen5 { 5 } else { 3 },
        bind_turns_max: match generation {
            Generation::Gen1 | Generation::Gen2 => 5,
            Generation::Gen3 | Generation::Gen4 => 6,
            _ => 6,
        },
        grip_claw_bind_turns: if generation >= Generation::Gen5 { 8 } else { 6 },
        binding_band_damage_divisor: if generation >= Generation::Gen6 { 6 } else { 8 },
        big_root_truncates: generation <= Generation::Gen4,
        any_switch_in_reach: if generation == Generation::Gen3 {
            AnySwitchInReach::EntrantAndFirstSlot
        } else {
            AnySwitchInReach::Everyone
        },
        shell_bell: match generation {
            Generation::Gen3 => ShellBellCount::EachHit,
            Generation::Gen4 => ShellBellCount::MoveWithSubstitutes,
            _ => ShellBellCount::Move,
        },
        bind_damage_divisor: if generation >= Generation::Gen6 {
            8
        } else {
            16
        },
        ghost_escapes_trapping: generation >= Generation::Gen6,
        ingrain_grounds: generation >= Generation::Gen4,
        taunt_before_field_blocks: matches!(generation, Generation::Gen3 | Generation::Gen4),
        taunt_spares_me_first: generation >= Generation::Gen5,
        attract_after_paralysis: matches!(
            generation,
            Generation::Gen2 | Generation::Gen3 | Generation::Gen4
        ),
        recharge_check: match generation {
            Generation::Gen1 => RechargeCheck::AfterFlinch,
            Generation::Gen3 | Generation::Gen4 => RechargeCheck::AfterSleepAndFreeze,
            _ => RechargeCheck::First,
        },
        moves_leaving_no_last_move: if generation == Generation::Gen2 {
            GEN2_NO_LAST_MOVE
        } else {
            &[]
        },
        blocked_move_clears_last_move: matches!(generation, Generation::Gen3 | Generation::Gen4),
        sleep_or_freeze_clears_last_move: generation == Generation::Gen1,
        recharge_sleep_bug: generation == Generation::Gen1,
        flinch_clears_recharge: generation == Generation::Gen1,
        follow_me_on_slot: generation == Generation::Gen3,
        substitute_recoil_one: generation == Generation::Gen2,
        substitute_gen2_quirks: generation == Generation::Gen2,
        disable_gen1: generation == Generation::Gen1,
        disable_needs_the_move_held: generation <= Generation::Gen4,
        switch_in_clears_last_moves: generation <= Generation::Gen2,
        last_item_passes_to_entrant: generation <= Generation::Gen4,
        embargo_turns: 5,
        embargo_fails_after_priority_item: generation == Generation::Gen4,
        frisk_one_random_foe: matches!(generation, Generation::Gen4 | Generation::Gen5),
        forewarn_names_the_foe: generation >= Generation::Gen5,
        self_switch_passes_last_move: generation == Generation::Gen4,
        weather_heal_full_hp_not_fail: generation >= Generation::Gen8,
        cure_target_nothing_not_fail: generation >= Generation::Gen8,
        target_heal_nothing_not_fail: generation >= Generation::Gen8,
        heal_block_stops_every_heal: generation >= Generation::Gen5,
        mental_herb_cures_only_infatuation: generation <= Generation::Gen4,
        download_skips_substitutes: generation <= Generation::Gen4,
        entry_boost_once_per_battle: generation >= Generation::Gen9,
        life_orb_spares: if generation >= Generation::Gen7 {
            LifeOrbSpares::ForcedOut
        } else if generation >= Generation::Gen5 {
            LifeOrbSpares::OneHitKo
        } else {
            LifeOrbSpares::Nothing
        },
        guards_roll_stall: generation == Generation::Gen5,
        redirect_ability_foes_only: generation == Generation::Gen3,
        fainted_ally_retargets_self: generation != Generation::Gen5,
        redirect_reads_dex_type: generation == Generation::Gen3,
        protect_stall: match generation {
            g if g >= Generation::Gen6 => ProtectStallRules::Growing {
                initial: 3,
                multiplier: 3,
                max: 729,
                failure_ends: true,
            },
            Generation::Gen5 => ProtectStallRules::Growing {
                initial: 2,
                multiplier: 2,
                max: 256,
                failure_ends: false,
            },
            Generation::Gen3 | Generation::Gen4 => ProtectStallRules::Growing {
                initial: 2,
                multiplier: 2,
                max: 8,
                failure_ends: false,
            },
            _ => ProtectStallRules::Halving { initial: 127 },
        },
        powder_immunity: generation >= Generation::Gen6,
        wide_guard_blocks_status: generation >= Generation::Gen7,
        kings_shield_attack_drop: if generation >= Generation::Gen8 {
            -1
        } else {
            -2
        },
        broken_protection_gen6: generation >= Generation::Gen6,
        typed_sure_hit: match generation {
            Generation::Gen6 | Generation::Gen7 => Some(TypedSureHit::Volatile),
            _ if generation >= Generation::Gen8 => Some(TypedSureHit::HitSteps),
            _ => None,
        },
        substitute_broken_marker: matches!(generation, Generation::Gen3 | Generation::Gen4),
        substitute_broken_cleared_by_foe_entry: generation == Generation::Gen4,
        intimidate_blocked_by_u_turn_broken_substitute: generation == Generation::Gen4,
        intimidate_silent_without_reachable_foe: matches!(
            generation,
            Generation::Gen3 | Generation::Gen4
        ),
        volatile_visibility: visibility::volatile_visibility(generation),
        tailwind_turns: if generation == Generation::Gen4 { 3 } else { 4 },
        tailwind_ticks_first: generation == Generation::Gen4,
        tailwind_speed_modifier: Fraction::new(2, 1),
        trick_room_turns: 5,
        weather_turns: 5,
        sun_fire_modifier: Fraction::new(3, 2),
        sun_water_modifier: Fraction::new(1, 2),
        rain_fire_modifier: Fraction::new(1, 2),
        rain_halves_sun_charge: (generation == Generation::Gen2).then(|| Fraction::new(1, 2)),
        rain_water_modifier: Fraction::new(3, 2),
        terrain: TerrainRules::for_generation(generation),
        defog: DefogRules::for_generation(generation),
        field: FieldRules::for_generation(generation),
        items: ItemTransferRules::for_generation(generation),
        self_faint: SelfFaintRules::for_generation(generation),
        switching: SwitchingRules::for_generation(generation),
        berries: BerryRules::for_generation(generation),
        retaliation: RetaliationRules::for_generation(generation),
        rampage: RampageRules::for_generation(generation),
        uproar: UproarRules::for_generation(generation),
        lock_on: LockOnRules::for_generation(generation),
        pp: PpRules::for_generation(generation),
        curse: CurseRules::for_generation(generation),
        fury_cutter: FuryCutterRules::for_generation(generation),
        rage: RageRules::for_generation(generation),
        truant: TruantRules::for_generation(generation),
        future_attack: FutureAttackRules::for_generation(generation),
        sky_drop_heavy_fails: generation >= Generation::Gen6,
        faint_bonds: FaintBondRules::for_generation(generation),
        identify: IdentifyRules::for_generation(generation),
        magnet_rise_fails_with_levitate: generation == Generation::Gen4,
        oblivious_covers_taunt: generation >= Generation::Gen6,
        soundproof_blocks_own_moves: generation <= Generation::Gen7,
        wonder_guard_spared_moves: if generation <= Generation::Gen4 {
            &[MoveId::FIRE_FANG]
        } else {
            &[]
        },
        anticipation_reads_hidden_power_type: generation >= Generation::Gen6,
        forewarn_ohko_power: if generation == Generation::Gen4 {
            160
        } else {
            150
        },
        powder_before_strong_weather: generation == Generation::Gen6,
        screens: ScreenRules::for_generation(generation),
        side_protections: SideProtectionRules::for_generation(generation),
    }
}
