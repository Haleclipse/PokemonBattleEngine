//! A confusion self-hit's damage: a 40-power typeless physical pseudo-move on the Pokémon itself.

use crate::dex::{
    MoveCategory, MoveFlags, MultiHit, PokemonType, PrimaryEffect, ResolvedMove, StatSources,
};
use crate::effects::moves::MoveBehavior;
use crate::engine::move_pipeline::pipeline::MovePipeline;
use crate::ids::{MoveId, PokemonId};
use crate::rules::{DamageAlgorithm, Fraction, TargetPattern};

impl<'a> MovePipeline<'a> {
    /// Gen 3-4 confusion self-hit (Showdown gen4 `getDamage(pokemon, pokemon, 40)`): the whole
    /// damage formula for a 40-power typeless physical pseudo-move the Pokémon uses on itself,
    /// so its Attack modifiers (Choice Band, Huge Power), base-power ones (Technician) and a
    /// burn all apply; it never crits and draws the usual damage roll.
    pub(crate) fn confusion_self_hit_damage(&mut self, pokemon: PokemonId) -> u16 {
        let pseudo_move = ResolvedMove {
            id: MoveId(0),
            name: "confused".into(),
            base_power: 40,
            accuracy: None,
            priority: 0,
            category: MoveCategory::Physical,
            // The cartridge's self-hit is Struggle's data (pokeplatinum `MOVE_STRUGGLE`), which
            // Slow Start reads; Showdown's pseudo-move has none (issues.md I177).
            data_category: MoveCategory::Physical,
            move_type: PokemonType::Typeless,
            target: TargetPattern::SelfOnly,
            is_spread: false,
            max_pp: 0,
            primary_effect: PrimaryEffect::Damage,
            flags: MoveFlags {
                protectable: false,
                bypass_substitute: true,
                contact: false,
                type_immunity: false,
                force_stab: false,
                immunity_ignored: false,
                sheer_force: false,
                sheer_force_boost: false,
                parental_bond: false,
                parental_bond_exempt: false,
                future_move: false,
                powder: false,
                defrost: false,
                fail_encore: false,
                heal: false,
                cant_use_twice: false,
                sound: false,
                bullet: false,
                punch: false,
                bite: false,
                pulse: false,
                slicing: false,
                gravity: false,
                stalling: false,
                wind: false,
                minimize: false,
                must_pressure: false,
                sleep_usable: false,
                callable: false,
                no_assist: false,
                no_sleep_talk: false,
                fail_copycat: false,
                fail_mimic: false,
                no_sketch: false,
                fail_instruct: false,
                fail_me_first: false,
                mirror: false,
                reflectable: false,
                snatch: false,
                dance: false,
                charge: false,
                recharge: false,
                pledge_combo: false,
            },
            secondaries: Vec::new(),
            has_secondaries: false,
            multi_hit: MultiHit::Single,
            recoil: None,
            drain: None,
            self_switch: None,
            force_switch: false,
            crit_ratio: 1,
            will_crit: Some(false),
            no_damage_variance: false,
            multi_accuracy: false,
            tracks_target: false,
            calls_move: false,
            breaks_protect: false,
            steals_boosts: false,
            smart_target: false,
            non_ghost_target: None,
            fixed_damage: None,
            self_destruct: None,
            ohko: None,
            stat_sources: StatSources::default(),
            thaws_target: false,
            ignores_ability: false,
            z_crystal: None,
            is_max: false,
            z_power: None,
            z_status: None,
            max_power: None,
            behavior: MoveBehavior::default(),
            unsupported: Vec::new(),
        };
        let breakdown = match self.rules.damage.algorithm {
            DamageAlgorithm::Cartridge(profile) => self.resolve_cartridge_damage(
                pokemon,
                pokemon,
                &pseudo_move,
                1,
                Fraction::ONE,
                profile,
                true,
            ),
            _ => self.resolve_standard_damage(pokemon, pokemon, &pseudo_move, 1, Fraction::ONE),
        };
        breakdown.final_damage.0
    }
}
