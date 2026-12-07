//! The custom primaries (`CustomPrimary`): the moves whose effect is code of their own, by move
//! (`custom`), and their run (`execute_custom`).

use super::behavior::{ExecuteMoveHandler, TryPrimaryHandler};
use super::{
    ability_change, acupressure, ally_switch, bide, calls, copy_move_slots, corrosive_gas, curse,
    disable, eating, faint_bonds, field, field_boosts, follow_me, grounding, guard, hazards,
    heal_and_cure, heal_bell, helping_hand, hp_cost_boosts, identify, ingrain, instruct,
    leech_seed, lock_on, magic_coat, me_first, no_effect, pain_split, protect, queue, refresh,
    rest, screens, self_boosts, snatch, spikes, spite, stage_swaps, stat_swaps, stealth_rock,
    stockpile, substitute, switching, tailwind, terrain, transform, trapping, trick, trick_room,
    types,
};
use crate::engine::{BattleContext, ConditionApplyError};
use crate::ids::{MoveId, PokemonId};
use crate::rules::ResolvedTarget;

/// A custom primary (DESIGN.md §15.2, §25): the code of the move's PrimaryEffect stage. The
/// Shell still owns everything around it — targeting, TryUse, the hit gate (TryHit, accuracy),
/// secondaries, self-switch and the switch / faint lifecycle. It names the upstream data it
/// consumes; anything else the snapshot declares for the move keeps it Unsupported, so a new
/// Showdown key or callback is never silently claimed.
#[derive(Clone, Copy)]
pub struct CustomPrimary {
    pub handler: ExecuteMoveHandler,
    /// Its `onTry` / `onPrepareHit`, before the `PrepareHit` handlers.
    pub tries: Option<TryPrimaryHandler>,
    /// The Showdown callbacks the handler stands for (upstream terms, data only).
    pub source_callbacks: &'static [&'static str],
    /// The Showdown data keys the handler consumes (`volatileStatus`, `sideCondition`, the
    /// effect's `condition` table …).
    pub source_keys: &'static [&'static str],
}

const fn primary(
    handler: ExecuteMoveHandler,
    source_callbacks: &'static [&'static str],
    source_keys: &'static [&'static str],
) -> Option<CustomPrimary> {
    Some(CustomPrimary {
        handler,
        tries: None,
        source_callbacks,
        source_keys,
    })
}

/// A custom primary whose `onTry` / `onPrepareHit` (`tries`) can fail it before `PrepareHit`.
const fn tried(
    handler: ExecuteMoveHandler,
    tries: TryPrimaryHandler,
    source_callbacks: &'static [&'static str],
    source_keys: &'static [&'static str],
) -> Option<CustomPrimary> {
    Some(CustomPrimary {
        handler,
        tries: Some(tries),
        source_callbacks,
        source_keys,
    })
}

/// Custom primaries whose effect cures other Pokémon's status (Jungle Healing, Lunar Blessing,
/// Worry Seed's wake-up): their `-curestatus` belongs to the move, not to the cured Pokémon's
/// own turn (the replay reads a move's log by this).
pub fn cures_targets(move_id: MoveId) -> bool {
    matches!(
        move_id,
        MoveId::JUNGLE_HEALING | MoveId::LUNAR_BLESSING | MoveId::WORRY_SEED
    )
}

/// Custom primaries whose `onTry` lets a snatched move through (`move.sourceEffect ===
/// 'snatch'`): Swallow, under `ConditionRules::snatched_swallow_skips_stockpile`.
pub fn tries_pass_snatched(move_id: MoveId) -> bool {
    move_id == MoveId::SWALLOW
}

/// The custom primaries, each with the upstream data it consumes (in every generation that
/// has the move; Gen 3 Follow Me is a `slotCondition`, later ones a `volatileStatus`).
pub fn custom(move_id: MoveId) -> Option<CustomPrimary> {
    const SIDE: &[&str] = &["condition", "sideCondition"];
    const VOLATILE: &[&str] = &["condition", "volatileStatus"];
    const TERRAIN: &[&str] = &["condition", "terrain"];
    const PSEUDO_WEATHER: &[&str] = &["condition", "pseudoWeather"];
    const SPORT: &[&str] = &["condition", "pseudoWeather", "volatileStatus"];
    // A stalling move: its `onPrepareHit` (the roll), `onHit` (the counter) and its volatile's
    // `condition` (the block, its contact punishment, Endure's `onDamage`).
    const STALL_CALLBACKS: &[&str] = &["onPrepareHit", "onHit"];
    const STALL_KEYS: &[&str] = &["condition", "stallingMove", "volatileStatus"];
    match move_id {
        MoveId::PROTECT => tried(
            protect::execute,
            protect::stalls,
            &["onPrepareHit", "onHit"],
            &["condition", "stallingMove", "volatileStatus"],
        ),
        // Detect sets Protect's volatile and declares no `condition` of its own.
        MoveId::DETECT => tried(
            protect::execute,
            protect::stalls,
            &["onPrepareHit", "onHit"],
            &["stallingMove", "volatileStatus"],
        ),
        MoveId::KINGS_SHIELD => tried(
            protect::kings_shield,
            protect::stalls,
            STALL_CALLBACKS,
            STALL_KEYS,
        ),
        MoveId::SPIKY_SHIELD => tried(
            protect::spiky_shield,
            protect::stalls,
            STALL_CALLBACKS,
            STALL_KEYS,
        ),
        MoveId::BANEFUL_BUNKER => tried(
            protect::baneful_bunker,
            protect::stalls,
            STALL_CALLBACKS,
            STALL_KEYS,
        ),
        MoveId::OBSTRUCT => tried(
            protect::obstruct,
            protect::stalls,
            STALL_CALLBACKS,
            STALL_KEYS,
        ),
        MoveId::SILK_TRAP => tried(
            protect::silk_trap,
            protect::stalls,
            STALL_CALLBACKS,
            STALL_KEYS,
        ),
        MoveId::BURNING_BULWARK => tried(
            protect::burning_bulwark,
            protect::stalls,
            STALL_CALLBACKS,
            STALL_KEYS,
        ),
        MoveId::MAX_GUARD => tried(
            protect::max_guard,
            protect::stalls,
            STALL_CALLBACKS,
            STALL_KEYS,
        ),
        MoveId::ENDURE => tried(
            protect::endure,
            protect::stalls,
            STALL_CALLBACKS,
            STALL_KEYS,
        ),
        MoveId::INGRAIN => primary(ingrain::execute, &[], VOLATILE),
        MoveId::SUBSTITUTE => primary(substitute::execute, &["onTryHit", "onHit"], VOLATILE),
        MoveId::STEALTH_ROCK => primary(stealth_rock::execute, &[], SIDE),
        MoveId::SPIKES => primary(spikes::spikes, &[], SIDE),
        MoveId::TOXIC_SPIKES => primary(spikes::toxic_spikes, &[], SIDE),
        MoveId::STICKY_WEB => primary(spikes::sticky_web, &[], SIDE),
        MoveId::LEECH_SEED => primary(leech_seed::execute, &[], VOLATILE),
        MoveId::DISABLE => primary(disable::execute, &["onTryHit"], VOLATILE),
        MoveId::FOLLOW_ME => tried(
            follow_me::execute,
            follow_me::tries,
            &["onTry"],
            &["condition", "slotCondition", "volatileStatus"],
        ),
        MoveId::RAGE_POWDER => tried(
            follow_me::rage_powder,
            follow_me::tries,
            &["onTry"],
            VOLATILE,
        ),
        MoveId::SPOTLIGHT => primary(follow_me::spotlight, &["onTryHit"], VOLATILE),
        MoveId::DESTINY_BOND => tried(
            faint_bonds::destiny_bond,
            faint_bonds::destiny_bond_tries,
            &["onPrepareHit"],
            VOLATILE,
        ),
        MoveId::GRUDGE => primary(faint_bonds::grudge, &[], VOLATILE),
        MoveId::BIDE => primary(bide::start, &["beforeMoveCallback"], VOLATILE),
        MoveId::TAILWIND => primary(tailwind::execute, &[], SIDE),
        MoveId::TRICK_ROOM => primary(trick_room::execute, &[], &["condition", "pseudoWeather"]),
        MoveId::ELECTRIC_TERRAIN => primary(terrain::electric, &[], TERRAIN),
        MoveId::GRASSY_TERRAIN => primary(terrain::grassy, &[], TERRAIN),
        MoveId::MISTY_TERRAIN => primary(terrain::misty, &[], TERRAIN),
        MoveId::PSYCHIC_TERRAIN => primary(terrain::psychic, &[], TERRAIN),
        MoveId::WIDE_GUARD => tried(
            guard::wide_guard,
            guard::guard_tries,
            &["onTry", "onHitSide"],
            &["condition", "sideCondition", "stallingMove"],
        ),
        MoveId::QUICK_GUARD => tried(
            guard::quick_guard,
            guard::guard_tries,
            &["onTry", "onHitSide"],
            &["condition", "sideCondition", "stallingMove"],
        ),
        MoveId::CRAFTY_SHIELD => tried(
            guard::crafty_shield,
            guard::crafty_shield_tries,
            &["onTry"],
            SIDE,
        ),
        MoveId::MAT_BLOCK => tried(
            guard::mat_block,
            guard::mat_block_tries,
            &["onTry"],
            &["condition", "sideCondition", "stallingMove"],
        ),
        MoveId::HELPING_HAND => primary(helping_hand::execute, &["onTryHit"], VOLATILE),
        MoveId::HEAL_BELL | MoveId::AROMATHERAPY => primary(heal_bell::execute, &["onHit"], &[]),
        MoveId::SKILL_SWAP => primary(ability_change::skill_swap, &["onHit"], &[]),
        MoveId::ROLE_PLAY => primary(ability_change::role_play, &["onTryHit", "onHit"], &[]),
        MoveId::ENTRAINMENT => primary(ability_change::entrainment, &["onTryHit", "onHit"], &[]),
        MoveId::SIMPLE_BEAM => primary(ability_change::simple_beam, &["onTryHit", "onHit"], &[]),
        MoveId::WORRY_SEED => primary(ability_change::worry_seed, &["onTryHit", "onHit"], &[]),
        MoveId::DOODLE => primary(ability_change::doodle, &["onHit"], &[]),
        MoveId::SOAK => primary(types::soak, &["onHit"], &[]),
        MoveId::MAGIC_POWDER => primary(types::magic_powder, &["onHit"], &[]),
        MoveId::CAMOUFLAGE => primary(types::camouflage, &["onHit"], &[]),
        MoveId::FORESTS_CURSE => primary(types::forests_curse, &["onHit"], &[]),
        MoveId::TRICK_OR_TREAT => primary(types::trick_or_treat, &["onHit"], &[]),
        MoveId::REFLECT_TYPE => primary(types::reflect_type, &["onHit"], &[]),
        MoveId::ELECTRIFY => primary(types::electrify, &["onTryHit"], VOLATILE),
        MoveId::CONVERSION => primary(types::conversion, &["onHit"], &[]),
        MoveId::CONVERSION_2 => primary(types::conversion2, &["onHit"], &[]),
        MoveId::REFRESH => primary(refresh::execute, &["onHit"], &[]),
        MoveId::REST => tried(rest::execute, rest::tries, &["onTry", "onHit"], &[]),
        // Their `onTryHit` (Gen 2 the target's Foresight / Lock-On, Gen 3+ the user's lock) and
        // `onHit`, and the `lockon` condition, as the generation keeps the lock
        // (`LockOnRules`).
        MoveId::LOCK_ON => primary(lock_on::execute, &["onTryHit", "onHit"], &["condition"]),
        MoveId::MIND_READER => primary(lock_on::execute, &["onTryHit", "onHit"], &[]),
        MoveId::SPITE => primary(spite::execute, &["onHit"], &[]),
        // Gen 2's `onTryHit` (the target's own Foresight) and Gen 5+'s (the other move's). Odor
        // Sleuth's `volatileStatus` is Foresight's condition.
        MoveId::FORESIGHT => primary(identify::foresight, &["onTryHit"], VOLATILE),
        MoveId::ODOR_SLEUTH => primary(identify::foresight, &["onTryHit"], &["volatileStatus"]),
        MoveId::MIRACLE_EYE => primary(identify::miracle_eye, &["onTryHit"], VOLATILE),
        // Their `onTry` (Gravity's, for a Z-move: Gravity's own `onBeforeMove` stops the move
        // otherwise) and conditions; Magnet Rise's refusal of a held-down user is its `tries`.
        MoveId::MAGNET_RISE => tried(
            grounding::magnet_rise,
            grounding::magnet_rise_tries,
            &["onTry"],
            VOLATILE,
        ),
        MoveId::TELEKINESIS => primary(grounding::telekinesis, &["onTry"], VOLATILE),
        MoveId::CURSE => primary(
            curse::execute,
            &["onModifyMove", "onTryHit", "onHit"],
            &["condition", "volatileStatus"],
        ),
        MoveId::BELLY_DRUM => primary(hp_cost_boosts::belly_drum, &["onHit"], &[]),
        MoveId::STOCKPILE => tried(
            stockpile::stockpile,
            stockpile::stockpile_tries,
            &["onTry"],
            VOLATILE,
        ),
        MoveId::NO_RETREAT => tried(
            self_boosts::no_retreat,
            self_boosts::no_retreat_tries,
            &["onTry"],
            &["condition", "volatileStatus", "boosts"],
        ),
        MoveId::TIDY_UP => primary(self_boosts::tidy_up, &["onHit"], &[]),
        MoveId::AUTOTOMIZE => primary(
            self_boosts::autotomize,
            &["onTryHit", "onHit"],
            &["boosts", "condition", "volatileStatus"],
        ),
        MoveId::PAIN_SPLIT => primary(pain_split::execute, &["onHit"], &[]),
        MoveId::ACUPRESSURE => primary(acupressure::execute, &["onHit"], &[]),
        MoveId::POWER_SPLIT => primary(stat_swaps::power_split, &["onHit"], &[]),
        MoveId::GUARD_SPLIT => primary(stat_swaps::guard_split, &["onHit"], &[]),
        MoveId::SPEED_SWAP => primary(stat_swaps::speed_swap, &["onHit"], &[]),
        MoveId::POWER_TRICK => primary(stat_swaps::power_trick, &[], VOLATILE),
        MoveId::SWALLOW => tried(
            stockpile::swallow,
            stockpile::swallow_tries,
            &["onTry", "onHit"],
            &[],
        ),
        MoveId::FLOWER_SHIELD => primary(field_boosts::flower_shield, &["onHitField"], &[]),
        MoveId::ROTOTILLER => primary(field_boosts::rototiller, &["onHitField"], &[]),
        MoveId::GEAR_UP => primary(field_boosts::gear_up, &["onHitSide"], &[]),
        MoveId::MAGNETIC_FLUX => primary(field_boosts::magnetic_flux, &["onHitSide"], &[]),
        MoveId::VENOM_DRENCH => primary(field_boosts::venom_drench, &["onHit"], &[]),
        MoveId::HAPPY_HOUR => primary(field_boosts::happy_hour, &["onTryHit"], &[]),
        MoveId::JUNGLE_HEALING => primary(heal_and_cure::jungle_healing, &["onHit"], &[]),
        MoveId::LUNAR_BLESSING => primary(heal_and_cure::lunar_blessing, &["onHit"], &[]),
        MoveId::TAKE_HEART => primary(heal_and_cure::take_heart, &["onHit"], &[]),
        MoveId::STRENGTH_SAP => primary(heal_and_cure::strength_sap, &["onHit"], &[]),
        MoveId::FILLET_AWAY => tried(
            hp_cost_boosts::fillet_away,
            hp_cost_boosts::fillet_away_tries,
            &["onTry", "onTryHit", "onHit"],
            &["boosts"],
        ),
        MoveId::CLANGOROUS_SOUL => tried(
            hp_cost_boosts::clangorous_soul,
            hp_cost_boosts::clangorous_soul_tries,
            &["onTry", "onTryHit", "onHit"],
            &["boosts"],
        ),
        // Gen 1's Haze is an `onHit` on the user (`ConditionRules::haze`).
        MoveId::HAZE => primary(stage_swaps::haze, &["onHitField", "onHit"], &[]),
        MoveId::PSYCH_UP => primary(stage_swaps::psych_up, &["onHit"], &[]),
        MoveId::TRANSFORM => primary(transform::transform, &["onHit"], &[]),
        MoveId::HEART_SWAP => primary(stage_swaps::heart_swap, &["onHit"], &[]),
        MoveId::POWER_SWAP => primary(stage_swaps::power_swap, &["onHit"], &[]),
        MoveId::GUARD_SWAP => primary(stage_swaps::guard_swap, &["onHit"], &[]),
        MoveId::TOPSY_TURVY => primary(stage_swaps::topsy_turvy, &["onHit"], &[]),
        // Gen 1's are volatiles on the user whose `onTryHit` fails when one is already up.
        MoveId::REFLECT => primary(
            screens::reflect,
            &["onTryHit"],
            &["condition", "sideCondition", "volatileStatus"],
        ),
        MoveId::LIGHT_SCREEN => primary(
            screens::light_screen,
            &["onTryHit"],
            &["condition", "sideCondition", "volatileStatus"],
        ),
        MoveId::AURORA_VEIL => primary(screens::aurora_veil, &[], SIDE),
        // Gen 1-2 Mist is a volatile on the user.
        MoveId::MIST => primary(
            screens::mist,
            &[],
            &["condition", "sideCondition", "volatileStatus"],
        ),
        MoveId::SAFEGUARD => primary(screens::safeguard, &[], SIDE),
        MoveId::LUCKY_CHANT => primary(screens::lucky_chant, &[], SIDE),
        MoveId::PERISH_SONG => primary(switching::perish_song, &["onHitField"], &["condition"]),
        // Parting Shot sends its user out itself (Gen 7+: only after a drop).
        MoveId::PARTING_SHOT => primary(switching::parting_shot, &["onHit"], &["selfSwitch"]),
        MoveId::CHILLY_RECEPTION => {
            primary(switching::chilly_reception, &[], &["condition", "weather"])
        }
        // Gen 1-7's `onTry` is `false`.
        MoveId::TELEPORT => tried(
            switching::teleport,
            switching::teleport_tries,
            &["onTry"],
            &[],
        ),
        // Their `self.onHit` only spares the user Pursuit (`skipBeforeSwitchOutEventFlag`).
        MoveId::BATON_PASS => primary(switching::baton_pass, &["onHit", "self:onHit"], &[]),
        MoveId::SHED_TAIL => primary(
            switching::shed_tail,
            &["onTryHit", "onHit", "self:onHit"],
            &["volatileStatus"],
        ),
        MoveId::GRAVITY => primary(field::gravity, &[], PSEUDO_WEATHER),
        MoveId::WISH => primary(field::wish, &[], &["condition", "slotCondition"]),
        // Gen 4's `onAfterMove` is the slot's refill at once (`SlotHealRules::Immediate`).
        MoveId::HEALING_WISH => primary(
            field::healing_wish,
            &["onTryHit", "onAfterMove"],
            &["condition", "slotCondition"],
        ),
        MoveId::LUNAR_DANCE => primary(
            field::lunar_dance,
            &["onTryHit", "onAfterMove"],
            &["condition", "slotCondition"],
        ),
        // Its `selfSwitch` only makes Showdown ask the side (`BattleRequest::Revive`).
        MoveId::REVIVAL_BLESSING => primary(
            field::revival_blessing,
            &["onTryHit"],
            &["condition", "slotCondition", "selfSwitch"],
        ),
        MoveId::WONDER_ROOM => primary(field::wonder_room, &[], PSEUDO_WEATHER),
        MoveId::MAGIC_ROOM => primary(field::magic_room, &[], PSEUDO_WEATHER),
        MoveId::CORROSIVE_GAS => primary(corrosive_gas::corrosive_gas, &["onHit"], &[]),
        MoveId::TRICK => primary(trick::trick, &["onHit"], &[]),
        MoveId::SWITCHEROO => primary(trick::switcheroo, &["onHit"], &[]),
        MoveId::BESTOW => primary(trick::bestow, &["onHit"], &[]),
        MoveId::RECYCLE => primary(trick::recycle, &["onHit"], &[]),
        MoveId::STUFF_CHEEKS => primary(eating::stuff_cheeks, &["onHit"], &[]),
        MoveId::TEATIME => primary(eating::teatime, &["onHitField"], &[]),
        MoveId::ION_DELUGE => primary(field::ion_deluge, &[], PSEUDO_WEATHER),
        MoveId::FAIRY_LOCK => primary(field::fairy_lock, &[], PSEUDO_WEATHER),
        // Gen 3-5 a `volatileStatus` on the user, Gen 6-7 a `pseudoWeather`.
        MoveId::MUD_SPORT => primary(field::mud_sport, &[], SPORT),
        MoveId::WATER_SPORT => primary(field::water_sport, &[], SPORT),
        MoveId::DEFOG => primary(hazards::defog, &["onHit"], &[]),
        MoveId::MEAN_LOOK | MoveId::BLOCK | MoveId::SPIDER_WEB => {
            primary(trapping::mean_look, &["onHit"], &[])
        }
        MoveId::OCTOLOCK => primary(trapping::octolock, &[], VOLATILE),
        MoveId::COURT_CHANGE => primary(hazards::court_change, &["onHitField"], &[]),
        // Magic Coat's reflection hooks are its `condition`'s (`onTryHit`, Gen 5+
        // `onAllyTryHitSide`), which the hit gate runs (§42.8), not callbacks of the move.
        MoveId::MAGIC_COAT => primary(magic_coat::execute, &[], VOLATILE),
        // Snatch's steal is its `condition`'s `onAnyPrepareHit`, which the Shell runs
        // (§42.8), not a callback of the move.
        MoveId::SNATCH => primary(snatch::execute, &[], VOLATILE),
        // Me First's `onTryHit` (`callsMove`, its `condition` is the boost marker).
        MoveId::ME_FIRST => primary(me_first::execute, &["onTryHit"], &["condition"]),
        // Ally Switch's `onPrepareHit` (Gen 9's chance) and `onHit` (the swap); its
        // `condition` is the counter volatile.
        MoveId::ALLY_SWITCH => tried(
            ally_switch::execute,
            ally_switch::try_switch,
            &["onHit", "onPrepareHit"],
            &["condition"],
        ),
        // The Pledges need no custom primary: their behavior is data (the combo table in
        // `engine::pledges` and the Shell's hooks).
        MoveId::FIRE_PLEDGE | MoveId::GRASS_PLEDGE | MoveId::WATER_PLEDGE => None,
        MoveId::MIMIC => primary(copy_move_slots::mimic, &["onHit"], &[]),
        MoveId::INSTRUCT => primary(instruct::execute, &["onHit"], &[]),
        MoveId::SKETCH => primary(copy_move_slots::sketch, &["onHit"], &[]),
        MoveId::SPLASH => primary(no_effect::nothing, &["onTry", "onTryHit"], &[]),
        MoveId::CELEBRATE => primary(no_effect::nothing, &["onTryHit"], &[]),
        MoveId::HOLD_HANDS => primary(no_effect::nothing, &[], &[]),
        MoveId::METRONOME => primary(calls::metronome, &["onHit"], &[]),
        MoveId::ASSIST => primary(calls::assist, &["onHit"], &[]),
        MoveId::SLEEP_TALK => tried(
            calls::sleep_talk,
            calls::sleep_talk_tries,
            &["onHit", "onTry", "onTryHit"],
            &[],
        ),
        MoveId::COPYCAT => primary(calls::copycat, &["onHit"], &[]),
        MoveId::NATURE_POWER => primary(calls::nature_power, &["onHit", "onTryHit"], &[]),
        MoveId::MIRROR_MOVE => primary(calls::mirror_move, &["onTryHit", "onHit"], &[]),
        MoveId::AFTER_YOU => primary(queue::after_you, &["onHit"], &[]),
        MoveId::QUASH => primary(queue::quash, &["onHit"], &[]),
        _ => None,
    }
}

pub fn execute_custom(
    move_id: MoveId,
    ctx: &mut BattleContext<'_>,
    user: PokemonId,
    targets: &[ResolvedTarget],
) -> Result<(), ConditionApplyError> {
    match custom(move_id) {
        Some(primary) => (primary.handler)(ctx, user, targets),
        None => Ok(()),
    }
}
