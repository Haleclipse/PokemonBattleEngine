//! `MoveBehavior`: a move's typed behavior beside its dex data, and the values its fields take
//! (DESIGN.md §25.1).

use super::components::COMPONENTS;
use crate::dex::TwoTurnSpec;
use crate::effects;
use crate::engine::{BasePowerContext, BattleContext, ConditionApplyError};
use crate::ids::{MoveId, PokemonId};
use crate::rules::{Fraction, ResolvedTarget};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct BasePower(pub u16);

/// Showdown `onBasePower` / `onAllyBasePower`: a participant in the BasePower chain. Given the
/// base power and the chain so far, it returns its 4096-based modifier (or `None`); the chain is
/// combined with `chainModify` and applied once (DESIGN.md §22.5).
pub type BasePowerChainHandler = for<'a> fn(&BasePowerContext<'a>, BasePower, u32) -> Option<u32>;
/// A custom primary effect's code (Protect, Substitute, Stealth Rock …): the move's effect on
/// the targets that passed the hit gate. The only move behavior that is code, not data.
pub type ExecuteMoveHandler = for<'a> fn(
    &mut BattleContext<'a>,
    PokemonId,
    &[ResolvedTarget],
) -> Result<(), ConditionApplyError>;

/// A custom primary's own `onTry` / `onPrepareHit` on its user: asked by the Move Shell before
/// the `PrepareHit` event's handlers (Protean, Libero), so a move it fails never reaches them
/// (Showdown `trySpreadMoveHit`: `singleEvent('Try')`, the move's `PrepareHit`, then
/// `runEvent('PrepareHit')`).
pub type TryPrimaryHandler =
    for<'a> fn(&mut BattleContext<'a>, PokemonId) -> Result<(), ConditionApplyError>;

/// A Z-Move's own terrain (Genesis Supernova's `secondary.self.onHit`, DESIGN.md §44.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZTerrain {
    Psychic,
}

/// A Max Move's own `self.onHit` (DESIGN.md §44.5), which runs only while its user is Dynamaxed:
/// the side's boost, the foes' drop, a weather or a terrain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaxMoveEffect {
    /// Max Airstream, Max Knuckle, Max Ooze, Max Steelspike, Max Quake: the user and its allies.
    TeamBoost(&'static [(crate::state::Stat, i8)]),
    /// Max Strike, Max Darkness, Max Flutterby, Max Phantasm, Max Wyrmwind: the user's foes.
    FoeDrop(&'static [(crate::state::Stat, i8)]),
    Weather(crate::state::WeatherKind),
    Terrain(crate::state::TerrainKind),
}

/// A move's behavior as data (DESIGN.md §22.6-22.8, §25.1). Every field is a component standing for
/// the Showdown callbacks `COMPONENTS` lists; the dex keeps, per generation, only the components
/// whose callbacks that generation declares (`ResolvedMove.behavior`), and the engine reads nothing
/// else. What a move does that is not data is a custom primary (`custom`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MoveBehavior {
    /// The move charges for a turn (DESIGN.md §15.5); the Shell owns the two-turn structure,
    /// the spec only says whether the charge can be skipped and where the user hides.
    pub two_turn: Option<TwoTurnSpec>,
    /// Showdown `onTry`: checked after targeting, before the hit steps; failing makes the move
    /// fail (`-fail`) with its PP spent (Fake Out after the first action).
    pub try_use: Option<TryUse>,
    /// Belch, Stuff Cheeks (`onDisableMove`): the move is off the request while its `try_use`
    /// does not hold (`ChoiceError::MoveDisabledByItself`).
    pub self_disables: bool,
    /// The move never misses (and reaches a semi-invulnerable target) when its user has this
    /// type, from the generation `ConditionRules::typed_sure_hit` says (Toxic: Poison).
    pub sure_hit_user_type: Option<crate::dex::PokemonType>,
    /// Damage that replaces the formula (Super Fang, Ruination: half the target's HP); the
    /// dex merges it with the snapshot's `damage` key into `ResolvedMove.fixed_damage`.
    /// Showdown: `damageCallback`.
    pub damage_override: Option<crate::dex::FixedDamage>,
    /// Showdown `basePowerCallback` as data (DESIGN.md §22.7).
    pub power_formula: Option<PowerFormula>,
    /// Showdown `onBasePower` as data: a BasePower chain participant when its condition holds.
    pub power_boost: Option<PowerBoost>,
    /// Showdown `onModifyMove` changing the accuracy with the weather (Thunder, Blizzard).
    pub weather_accuracy: Option<WeatherAccuracy>,
    /// Showdown `onModifyMove` doubling the stat changes in sun (Growth).
    pub sun_doubles_boosts: bool,
    /// Showdown `onHit` healing by the weather (Moonlight, Shore Up).
    pub weather_heal: Option<WeatherHeal>,
    /// Showdown `onTryHit` refusing the move (`-fail`) unless this holds, as the hit lands —
    /// after the accuracy check, before a Substitute (Yawn, Gen 4 Embargo).
    pub target_rule: Option<TargetRule>,
    /// Psycho Shift (`onTryHit`, `self.onHit`): the user's status goes to the target — the move
    /// fails when the user has none — and once it took there the user is cured.
    pub status_transfer: bool,
    /// Purify's `onHit`: the target's status is cured, and only then the user heals this share
    /// of its max HP (rounded up).
    pub cure_target: Option<Fraction>,
    /// Gen 1 Recover / Soft-Boiled (`onHit` in place of the `heal` key): the user heals this
    /// share of its max HP, a `StatusMoveEffect::Heal` — failing, as the gen1 mod has it, when
    /// `ConditionRules::heal_fails_255_short` says.
    pub on_hit_heal: Option<Fraction>,
    /// Heal Pulse / Floral Healing (`onHit`): the target heals half its max HP (rounded up),
    /// more when `TargetHeal::more_when` holds.
    pub target_heal: Option<TargetHeal>,
    /// Heal Block's `durationCallback`: a Heal Block this move inflicts lasts this many turns
    /// instead of 5 (Psychic Noise: 2). See `heal_block_turns`.
    pub heal_block_turns: Option<u8>,
    /// Sparkling Aria's `onAfterMove`: once the move is over, each target it hit is cured of a
    /// burn if its secondary reached it (the `SparklingAria` mark) or the move hit several
    /// targets — unless the user is down or Sheer Force took the secondary.
    pub cures_burn_after_move: bool,
    /// Showdown `onTryHit` that only fails against a Dynamax target (Low Kick, Heavy Slam):
    /// the engine never enables Dynamax (`SpecialMechanics::dynamax`), so no target is one.
    pub dynamax_only_try_hit: bool,
    /// Facade: from the generation `DamageRules::move_can_ignore_burn` says, a burned user's
    /// damage is not halved (Showdown's `move.id !== 'facade'` in `modifyDamage`: no callback).
    pub ignores_burn_drop: bool,
    /// Chloroblast: recoil of this fraction of the user's max HP whenever the move dealt
    /// damage; the dex merges it into `ResolvedMove.recoil` (Showdown's `move.id ===
    /// 'chloroblast'` in `spreadMoveHit` / `calcRecoilDamage`: no callback).
    pub max_hp_recoil: Option<Fraction>,
    /// Hydro Steam: sun boosts it like a Fire move instead of weakening it, when the user is in
    /// the sun (Showdown's `move.id === 'hydrosteam'` in `sunnyday`'s `onWeatherModifyDamage`:
    /// no callback).
    pub sun_boosted: bool,
    /// Struggle from Gen 2: typeless (Showdown `onModifyMove`: `move.type = '???'`), so neutral
    /// against every type and never STAB.
    pub typeless: bool,
    /// Showdown `onEffectiveness`: the move's own effectiveness against one defending type.
    pub effectiveness: Option<TypeEffectiveness>,
    /// Showdown `onDamage` (False Swipe, Hold Back, priority -20): a hit that would knock the
    /// target out leaves it at 1 HP.
    pub spares_target: bool,
    /// Showdown `onAfterMove` with `mindBlownRecoil` (Mind Blown, Steel Beam): once the move is
    /// over — hit, missed or failed — the user loses this fraction of its max HP, rounded.
    pub self_damage_after_move: Option<Fraction>,
    /// Showdown `onMoveFail` with `hasCrashDamage` (High Jump Kick, Jump Kick, Axe Kick,
    /// Supercell Slam): hitting no target crashes the user (`HitRules::crash`).
    pub crash_damage: bool,
    /// Showdown `onHit` curing the target of this status (Wake-Up Slap: sleep, Smelling Salts:
    /// paralysis) once the hit lands.
    pub cures_target_status: Option<crate::state::NonVolatileStatus>,
    /// Fling's `onHit` from its item's `fling.effect` (White Herb, Mental Herb), set as the
    /// move is prepared (`engine::prepared_move`, DESIGN.md R-M8-86).
    pub flung_on_hit: Option<crate::effects::items::FlingEffect>,
    /// Clear Smog's `onHit`: the target's stat stages go back to 0 once the hit lands
    /// (`BattleContext::clear_stages`).
    pub clears_target_stages: bool,
    /// Spit Up's `onAfterMove`: once the move is over (hit, missed or failed after BeforeMove),
    /// the user's Stockpile ends (`BattleContext::end_stockpile`).
    pub ends_stockpile: bool,
    /// Trump Card: its PP takes no PP Ups (Showdown's `move.id === 'trumpcard'` in the
    /// `Pokemon` constructor: no callback).
    pub no_pp_boosts: bool,
    /// Showdown `onTryImmunity` as data.
    pub try_immunity: Option<TryImmunity>,
    /// Gen 2 Swagger's `onTryHit`, after the accuracy roll: the move misses a target whose
    /// Attack is maxed out (stage +6, or 999 with its stages).
    pub misses_maxed_attack: bool,
    /// Swagger behind a Gen 2 Substitute: its stat stages go through, its confusion is dropped
    /// (Showdown's gen2 `substitute` names Swagger by id: no callback;
    /// `ConditionRules::substitute_gen2_quirks`).
    pub boosts_through_gen2_substitute: bool,
    /// Mean Look, Spider Web: a Gen 2 Substitute lets them through (Showdown's gen2
    /// `substitute` stops a status move only for a status, stages, confusion or its named few;
    /// pokecrystal's `BattleCommand_ArenaTrap` checks no Substitute, R-M8-115).
    pub through_gen2_substitute: bool,
    /// Fell Stinger's `onAfterMoveSecondarySelf`: the user raises this stat when the move's
    /// target is down after the move (by `HitRules::knock_out_boost_stages`).
    pub knock_out_boost: Option<crate::state::Stat>,
    /// Order Up's `onAfterMoveSecondarySelf` (DESIGN.md §43.4): the commanded Dondozo raises a
    /// stat by the forme of the Tatsugiri in its mouth.
    pub order_up: bool,
    /// Relic Song's `onAfterMoveSecondarySelf` (DESIGN.md §43.4): a user of this species of its
    /// own, not transformed, switches between its two formes once the move did something —
    /// unless Sheer Force kept the event from running.
    pub forme_toggle: Option<(crate::ids::SpeciesId, crate::ids::SpeciesId)>,
    /// A secondary's own `onHit` as data: the effect it applies, on its condition (Burning
    /// Jealousy, Alluring Voice).
    pub secondary_on_hit: Option<SecondaryOnHit>,
    /// Gen 4-5 Chatter's `onModifyMove`: the move's secondaries need the user to be this
    /// species (Chatot).
    pub secondaries_need_user_species: Option<crate::ids::SpeciesId>,
    /// Gen 2 Tri Attack's `onHit` (`move.statusRoll`): its random status is drawn on every hit
    /// before the secondary's chance, and a frozen target thaws when the draw is a burn.
    pub status_pick_before_chance: bool,
    /// A power drawn as the move starts (Showdown `onModifyMove`, announced at
    /// `onUseMoveMessage`): Magnitude.
    pub random_power: Option<RandomPower>,
    /// The move sets its own type as it starts (Showdown `onModifyType`, and Weather Ball's
    /// `onModifyMove` doubling its power): `engine::modified_move`.
    pub own_type: Option<OwnType>,
    /// Showdown `onBasePower` with a chance (Fickle Beam: 3 / 10 to double, announced with
    /// `-activate|user|move: Fickle Beam`), rolled after the critical-hit check.
    pub power_chance: Option<PowerChance>,
    /// A callback that only prints a line and changes nothing in the battle.
    pub announcement: Option<Announcement>,
    /// Ivy Cudgel's animation-only `onPrepareHit` (`TypeAnimation`).
    pub type_animation: Option<TypeAnimation>,
    /// Echoed Voice's `onTryMove` and `condition`: the move starts or renews the Echoed Voice
    /// field condition (`FieldState::echo`) before its hit steps.
    pub echoes: bool,
    /// Round's `onTry`: the next queued action using the same move, either side's, moves to the
    /// front of the queue (Showdown `queue.prioritizeAction`), marked as prioritized by it.
    pub prioritizes_same_move: bool,
    /// Beat Up's `onModifyMove` (and its Gen 3-4 `condition`): one hit per party member taking
    /// part (`engine::beat_up_members`), as `DamageRules::beat_up` says.
    pub beat_up: bool,
    /// Shell Side Arm's `onModifyMove`: physical, with contact, when its physical estimate
    /// against the target beats the special one (`engine::physical_by_estimate`); a tie flips a
    /// coin.
    pub category_by_estimate: bool,
    /// Photon Geyser's `onModifyMove`: physical when the user's staged Attack beats its staged
    /// Special Attack (`engine::modified_move`).
    pub category_by_stats: bool,
    /// Tera Blast (DESIGN.md §44.6): while its user is Terastallized the move takes the Tera
    /// type, is physical when the user's Attack (stages, no modifiers) beats its Special
    /// Attack, and — Stellar — has 100 power and drops the user's Attack and Special Attack by
    /// one. Its type is not changed by a Normal-type ability (`onModifyType`'s Tera Blast
    /// exception).
    pub tera_blast: bool,
    /// Tera Starstorm: for a Terapagos-Stellar its type is Stellar, it aims at all adjacent
    /// foes, and (Terastallized) it is physical when the user's Attack beats its Special
    /// Attack.
    pub tera_starstorm: bool,
    /// Gen 2 Present (Showdown's gen2 `getDamage`, `move.id === 'present'`: no callback): the
    /// cartridge's glitch reads Attack 10, the attacker's last type's index as the Defense and
    /// the defender's as the level (`-hint`). Only the Gen 2 formula reads it.
    pub type_index_damage: bool,
    /// Pollen Puff (`onTryHit`, `onHit`, `onTryMove`): aimed at an ally, it has no power and
    /// heals this fraction of the ally's max HP (rounded down) instead. Its `onTryMove` stops it
    /// when its user is under Heal Block.
    pub ally_heal: Option<Fraction>,
    /// Brick Break, Psychic Fangs, Raging Bull (`onTryHit`, as the hit lands, before a
    /// Substitute can take it): the screens come down (`BattleContext::break_screens`).
    pub breaks_screens: bool,
    /// Grassy Glide (`onModifyPriority`): +1 priority while this terrain is up and the user is
    /// grounded.
    pub terrain_priority: Option<crate::state::TerrainKind>,
    /// Expanding Force (`onModifyMove`): in this terrain, a grounded user's move hits all
    /// adjacent foes (`engine::modified_move`, the targets resolved again).
    pub terrain_spread: Option<crate::state::TerrainKind>,
    /// Secret Power (`onModifyMove`): in a terrain its secondary is the terrain's (30 %
    /// paralysis, sleep, −1 Special Attack, −1 Speed); with none, its own.
    pub terrain_secondaries: bool,
    /// Rapid Spin, Mortal Spin, Stone Axe, Ceaseless Edge (`onAfterHit`, `onAfterSubDamage`):
    /// after a hit that reached the target's HP and its `DamagingHit` reactions, or as a
    /// Substitute takes the hit — while the user stands and Sheer Force has not dropped the
    /// move's secondaries (`!move.hasSheerForce`).
    pub after_hit: Option<AfterHitEffect>,
    /// Knock Off, Thief, Covet (`onAfterHit`, not `onAfterSubDamage`): the item a hit on the
    /// target's body takes (`BattleContext::knock_off`, `steal_item`).
    pub takes_item: Option<ItemTake>,
    /// Incinerate (`onHit` on each body it struck, before the secondaries): the target's berry
    /// — Gen 6+ its gem too — burns (`BattleContext::burn_item`).
    pub burns_item: bool,
    /// Bug Bite, Pluck (`onHit` on the body it struck, before the secondaries): the user takes
    /// the target's berry and eats it (`BattleContext::steal_and_eat_berry`).
    pub steals_berry: bool,
    /// Fling (`onPrepareHit`, its `condition`): the user's item, if it can throw it
    /// (`engine::fling_item`), sets the power and what the hit does — a berry the target eats,
    /// a status or a flinch (`ItemBehavior::fling_effect`) as a secondary — and the user loses
    /// it at the next `Update` (`VolatileCondition::Fling`); the move fails otherwise.
    pub fling: bool,
    /// Natural Gift's `onPrepareHit`: the user's berry (`engine::natural_gift_berry`) sets the
    /// power and is used up — not eaten; the move fails without one. Its type is `own_type`.
    pub natural_gift: bool,
    /// Gen 2-4 Rapid Spin's `self.onHit`: as the move's self effects land on each hit (before
    /// its secondaries and the target's reactions, a Substitute's hit too), the user's side is
    /// cleared as `AfterHitEffect::ClearHazards` does.
    pub self_clears_hazards: bool,
    /// Burn Up, Double Shock: the move's `onTryMove` stops it (`-fail`, neither failed nor
    /// succeeded) for a user without this type; its `self.onHit`, as Rapid Spin's lands on each
    /// hit, turns this type of the user's into `???` (`setType`).
    pub burns_up: Option<crate::dex::PokemonType>,
    /// Plasma Fists (`pseudoWeather: 'iondeluge'` on a damaging move, no callback): each hit on
    /// the target's body starts Ion Deluge (`runMoveEffects`, before the secondaries); the dex
    /// takes the key as consumed.
    pub starts_ion_deluge: bool,
    /// The move's own `onHit` on the target's body (before its secondaries) that is also its
    /// `onAfterSubDamage`, when a Substitute takes the hit (Steel Roller, Core Enforcer, Flame
    /// Burst).
    pub hit_or_sub: Option<HitOrSubEffect>,
    /// Genesis Supernova (DESIGN.md §44.4): the terrain this Z-Move lays on the field after its
    /// hit (`secondary.self.onHit`'s `field.setTerrain`).
    pub z_terrain: Option<ZTerrain>,
    /// A Max Move's `self.onHit` (DESIGN.md §44.5), run only while the user is Dynamaxed.
    pub max_move_effect: Option<MaxMoveEffect>,
    /// Chilly Reception, Focus Punch, Beak Blast, Shell Trap (`priorityChargeCallback`; Gen 3-4
    /// Focus Punch `beforeTurnCallback`): chosen, the move puts this volatile on its user as the
    /// turn begins (DESIGN.md §15.8).
    pub turn_start_volatile: Option<crate::state::VolatileConditionKind>,
    /// Gen 5+ Focus Punch (`beforeMoveCallback`): a user that lost its focus does not move — no
    /// PP spent, the move failed (`cant … Focus Punch`).
    pub lost_focus_stops: bool,
    /// Gen 3-4 Focus Punch (`onTry`): a user that lost its focus stops after spending the PP,
    /// neither succeeding nor failing.
    pub lost_focus_fails: bool,
    /// Beak Blast (`onAfterMove`): the user's turn-start volatile ends once the move is over.
    pub ends_turn_start_volatile: bool,
    /// Shell Trap (`onTryMove`): the move only goes ahead once a foe's physical hit armed it
    /// (`cant … Shell Trap`, neither succeeding nor failing).
    pub needs_armed_trap: bool,
    /// Counter, Mirror Coat (`beforeTurnCallback`, their volatile's `onRedirectTarget`), Metal
    /// Burst, Comeuppance (`onModifyTarget`): the move goes where the attacker it answers stood.
    pub strikes_back_at: Option<crate::dex::Retaliation>,
    /// Explosion, Self-Destruct (Showdown names them by id in `getDamage`, no callback): in the
    /// generations `SelfFaintRules::explosion_halves_defense` says, the target's Defense is
    /// halved.
    pub halves_defense: bool,
    /// Explosion, Self-Destruct, Misty Explosion, Mind Blown (Damp's `onAnyTryMove` names them
    /// by id, no callback of theirs): an active Damp stops the move before it starts.
    pub stopped_by_damp: bool,
    /// Thousand Waves, Jaw Lock (`onHit` on the target's body, before its secondaries): the
    /// target is trapped, with Jaw Lock the user too (DESIGN.md §30.8).
    pub hit_traps: Option<HitTrap>,
    /// Gen 1 Bind / Wrap / Clamp / Fire Spin (`self.volatileStatus: 'partialtrappinglock'`,
    /// `onTryMove`): the hit locks the user into the move, and the move ends its target's
    /// recharge turn even if it misses (DESIGN.md §30.9).
    pub binding_lock: bool,
    /// Pursuit (`beforeTurnCallback`): chosen, it marks the foes (Gen 2-3 the one it chose) as
    /// the turn begins; one of them switching out is struck first (DESIGN.md §15.11).
    pub marks_pursuit: bool,
    /// Gen 3+ Pursuit (`onModifyMove`): it never misses a Pokémon switching out.
    pub sure_hit_on_switching: bool,
    /// Rollout, Ice Ball (`onModifyMove`, `onAfterMove`, their `condition`): the move starts a
    /// chain that locks its user in until it misses or has hit five times (DESIGN.md §15.12).
    /// `onAfterMove` stores the doublings Gen 7 Disguise held back (`rolloutstorage`, issues.md
    /// I212); used on a storage, the move starts no chain.
    pub rolling: bool,
    /// Thrash, Petal Dance, Outrage, Raging Fury (`self.volatileStatus: 'lockedmove'`): the user
    /// is locked into the move for a few turns and confused when they end, as the generation
    /// counts them (`RampageRules`, DESIGN.md §15.12).
    pub rampage: bool,
    /// Gen 2 Thrash and its kind's `onMoveFail` (`addVolatile('lockedmove')` on a use that came
    /// to nothing): the lock does not wait for a hit. On the cartridge it starts as the move
    /// starts, hit or miss (`RampageCounter::Gen2Uses`, pokecrystal `BattleCommand_Rampage`
    /// ahead of `checkhit`), which this stands for.
    pub rampage_lock_at_start: bool,
    /// Gen 1-2 charging moves' `onPrepareHit` (`source.status !== 'slp'`): released while the
    /// user is asleep — only Sleep Talk gets one that far — the move fails (`-fail`).
    pub charge_fails_asleep: bool,
    /// Future Sight, Doom Desire (`onTry`, DESIGN.md §15.22): the use foresees an attack on the
    /// target's slot (`futuremove`) that strikes two turns later; it fails while one waits
    /// there.
    pub future_attack: bool,
    /// Sky Drop (DESIGN.md §15.23): the first turn carries the target up (`onTryHit`, sure to
    /// hit and without contact: `onModifyMove`), the next drops it (`onHit`) — or the drop fails
    /// (`onMoveFail`); the target must stand (`onTry`). Its `condition` is the `skydrop`
    /// volatile (`BattleContext::{lift, end_sky_drop}`).
    pub sky_drop: bool,
    /// Uproar (`self.volatileStatus: 'uproar'`, its `condition`, `onTryHit`): the user makes an
    /// uproar for a few turns, locked into the move, and no one falls asleep meanwhile; who it
    /// wakes, and when, is the generation's (`UproarRules`, DESIGN.md §15.12).
    pub uproar: bool,
    /// Rage (`self.volatileStatus: 'rage'` and its `condition`): a hit leaves the user raging,
    /// so that the hits it takes build its Attack — Gen 2 a count that multiplies Rage's damage —
    /// until the generation ends it (`RageRules`, DESIGN.md §15.19) — Gen 1's never: a lock (its
    /// condition's `onLockMove`).
    pub rage: bool,
    /// Glaive Rush (`self.volatileStatus: 'glaiverush'` and its `condition`: `onAccuracy`,
    /// `onSourceModifyDamage`, `onBeforeMove`): a hit leaves its user open — every move at it
    /// hits and deals double damage — until its next move attempt (DESIGN.md §15.20).
    pub glaive_rush: bool,
    /// Gen 3-4 Imprison (the gen4 mod's `onTryHit`): it fails unless a foe knows one of its
    /// user's moves.
    pub imprison_needs_shared_move: bool,
    /// Fire / Grass / Water Pledge (DESIGN.md §42.9): two allies' different Pledges in one turn
    /// combine — the second waits (`onPrepareHit` → `null`), the first runs at 150 power with the
    /// pair's type and side condition (`basePowerCallback`, `onModifyMove`).
    pub pledge_combo: bool,
}

/// Who a damaging move's hit traps (`MoveBehavior::hit_traps`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTrap {
    /// Thousand Waves: the target, by the user.
    Target,
    /// Jaw Lock: the user by the target, then the target by the user.
    Mutual,
}

/// What a hit on the body does with the target's item (`MoveBehavior::takes_item`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemTake {
    /// Knock Off: the item is gone.
    KnockOff,
    /// Thief, Covet: the user takes it.
    Steal,
}

/// What a move does after its hit (`MoveBehavior::after_hit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterHitEffect {
    /// Rapid Spin, Mortal Spin: the user's Leech Seed, its side's entry hazards and its bind
    /// end (`BattleContext::spin_away`).
    ClearHazards,
    /// Stone Axe, Ceaseless Edge: this entry hazard is laid on the user's foes' side (Stealth
    /// Rock, a layer of Spikes).
    LayHazard(crate::state::SideConditionKind),
    /// Ice Spinner: the terrain ends (`BattleContext::clear_terrain`).
    ClearTerrain,
}

/// Heal Pulse / Floral Healing's heal of their target (`StatusMoveEffect::TargetHeal`): half its
/// max HP rounded up, or `modify(maxhp, modifier)` (4096-based) when `more_when` holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetHeal {
    pub more_when: TargetHealWhen,
    pub modifier: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetHealWhen {
    /// Heal Pulse: the user has this ability (`hasAbility('megalauncher')`: 0.75).
    UserAbility(crate::ids::AbilityId),
    /// Floral Healing: this terrain is up (`field.isTerrain`, grounded or not: 0.667).
    Terrain(crate::state::TerrainKind),
}

/// Showdown callbacks that only announce something: the engine records the fact, it has nothing
/// to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Announcement {
    /// Gen 1-4 Pay Day's `onHit`: `-fieldactivate|move: Pay Day` (the coins are outside the
    /// battle).
    Coins,
    /// Poltergeist's `onTryHit`: `-activate|target|move: Poltergeist|<the target's item>`.
    TargetItem,
    /// Shell Side Arm's `onPrepareHit` (the animation), `onHit` and `onAfterSubDamage`
    /// (`-hint|<category> Shell Side Arm`).
    Category,
}

/// Ivy Cudgel's `onPrepareHit` is its animation only: `attrLastMove('[anim] Ivy Cudgel
/// <type>')` tells the client which type it turned out as, and no frame, decision or damage
/// reads it. The marker keeps the callback accounted for (DESIGN.md §43.4).
pub type TypeAnimation = bool;

/// A BasePower participant that applies by chance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerChance {
    pub numerator: u16,
    pub denominator: u16,
    /// 4096-based.
    pub modifier: u32,
}

/// How a move sets its own type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnType {
    /// Weather Ball: Fire in sun, Water in rain, Rock in a sandstorm, Ice in hail or snow,
    /// with its power doubled under any of them.
    Weather,
    /// Revelation Dance: the user's first type.
    UserFirstType,
    /// Raging Bull: the type its user's form gives it (Tauros-Paldea).
    UserSpecies(&'static [(crate::ids::SpeciesId, crate::dex::PokemonType)]),
    /// Terrain Pulse: the terrain's type, its power doubled, for a grounded user in one.
    Terrain,
    /// Hidden Power: the user's Hidden Power type (`PokemonState::hidden_power`).
    HiddenPower,
    /// Judgment, Multi-Attack, Techno Blast: the type the held Plate / Memory / Drive gives
    /// (`engine::plate_type` / `memory_type` / `drive_type`; DESIGN.md §43.4). The move's own
    /// type while it holds none.
    HeldItemType(ItemGift),
    /// Natural Gift: the type of the user's berry (`engine::natural_gift_berry`); Normal
    /// while it has none it can use.
    NaturalGift,
}

impl OwnType {
    /// Whether the type-changing abilities leave the move alone (Showdown's `noModifyType`: the
    /// `-ate` abilities' Judgment, Multi-Attack, Natural Gift, Revelation Dance, Techno Blast,
    /// Terrain Pulse and Weather Ball; Gen 7+ Normalize's adds Hidden Power). Raging Bull is in
    /// neither list: used by another than Tauros-Paldea it is a Normal move like any other
    /// (R-M9-49).
    pub fn spares_type_changers(&self) -> bool {
        !matches!(self, OwnType::UserSpecies(_))
    }
}

/// Which type gift of the held item `OwnType::HeldItemType` reads (Showdown `onPlate`,
/// `onMemory`, `onDrive`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemGift {
    /// `onPlate`: Judgment reads it; a type Z-Crystal's `onPlate` types Arceus but never the
    /// move (Judgment's own `!item.zMove`).
    Plate,
    /// `onMemory`: Multi-Attack.
    Memory,
    /// `onDrive`: Techno Blast.
    Drive,
}

/// A move's power drawn once as it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RandomPower {
    /// Magnitude 4-10 at 5 / 10 / 20 / 30 / 20 / 10 / 5 %, power 10 / 30 / 50 / 70 / 90 / 110 /
    /// 150 (`-activate|user|move: Magnitude|N`).
    Magnitude,
    /// Present's `random(10)`: 0-1 heal the target a quarter of its max HP (`move.heal`,
    /// `infiltrates`), 2-5 power 40, 6-8 power 80, 9 power 120.
    Present,
}

/// What a drawn value makes of the move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawnPower {
    Power(u16),
    /// No damage: the target is healed this fraction of its max HP instead.
    HealTarget(Fraction),
}

impl RandomPower {
    /// The values drawn (Magnitude's magnitudes) with their weights.
    pub const fn table(self) -> (&'static [u16], &'static [u16]) {
        match self {
            Self::Magnitude => (&[4, 5, 6, 7, 8, 9, 10], &[5, 10, 20, 30, 20, 10, 5]),
            Self::Present => (&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9], &[1; 10]),
        }
    }

    /// What a drawn value does.
    pub const fn effect(self, drawn: u16) -> DrawnPower {
        match self {
            Self::Magnitude => DrawnPower::Power(match drawn {
                4 => 10,
                5 => 30,
                6 => 50,
                7 => 70,
                8 => 90,
                9 => 110,
                _ => 150,
            }),
            Self::Present => match drawn {
                0 | 1 => DrawnPower::HealTarget(Fraction::new(1, 4)),
                2..=5 => DrawnPower::Power(40),
                6..=8 => DrawnPower::Power(80),
                _ => DrawnPower::Power(120),
            },
        }
    }
}

/// What a secondary's `onHit` does (the secondary table declares only its chance).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecondaryOnHit {
    pub effect: crate::dex::SecondaryEffect,
    pub requires: Option<crate::dex::SecondaryRequirement>,
}

/// A move's own effectiveness against each defending type (Showdown `onEffectiveness`, run
/// per type after the chart; immunities are the move type's, checked apart).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeEffectiveness {
    /// Flying Press: the chart's modifier times that of this second type.
    AlsoAs(crate::dex::PokemonType),
    /// Freeze-Dry: super effective against this type whatever the chart says.
    SuperEffectiveOn(crate::dex::PokemonType),
    /// Thousand Arrows (with `ignoreImmunity: {Ground: true}`): a Ground move that reaches a
    /// target off the ground, a Flying type's immunity counting as neutral (its
    /// `onEffectiveness` returns 0 where `runImmunity('Ground')` fails).
    GroundReachesTheAirborne,
}

/// Showdown `onTry` as data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TryUse {
    /// Fake Out, First Impression: only the user's first move action since it came in
    /// (`activeMoveActions`).
    FirstAction,
    /// Gen 3-4 Endeavor: only while the user has less HP than the target (`-fail`).
    UserHpBelowTarget,
    /// Gen 7+ Dark Void: only this species can use it (`-fail|user|move: Dark Void`). Showdown
    /// also lets a bounced one through (`move.hasBounced`); Magic Coat and Magic Bounce are not
    /// modelled yet.
    UserSpecies(crate::ids::SpeciesId),
    /// Aura Wheel: any forme of this species (`source.species.baseSpecies === 'Morpeko'`: the
    /// name its battling species is based on).
    UserSpeciesFamily(crate::ids::SpeciesId),
    /// Poltergeist: only against a target holding an item (`-fail`).
    TargetHoldsItem,
    /// Aurora Veil: only in this weather (hail / snow, `-fail`).
    InWeather(crate::state::WeatherKind),
    /// Gen 4 Feint: only against a target that is protecting itself (`-fail`).
    TargetProtected,
    /// Steel Roller: only while a terrain is up (`!isTerrain('')`).
    InTerrain,
    /// Sucker Punch, Thunderclap: only against a target that still has to move this turn, with
    /// a damaging move (or Me First), and is not recharging (`queue.willMove`).
    TargetAttacksNext,
    /// Upper Hand: only against a target that still has to move this turn, with a damaging
    /// move of raised priority (`move.priority > 0.1` as ordered).
    TargetUsesPriorityMove,
    /// Last Resort: the user knows it and at least one other move, and has used every other
    /// since it came in (`moveSlot.used`).
    OtherMovesUsed,
    /// Counter, Mirror Coat (Gen 3+), Metal Burst, Comeuppance: only with a hit this turn to
    /// strike back at (`engine::retaliation_record`).
    StrikesBack(crate::dex::Retaliation),
    /// Spit Up: only with a Stockpile (`-fail`).
    Stockpiled,
    /// Stuff Cheeks: only while the user holds a berry (`getItem().isBerry`: set aside or not).
    UserHoldsBerry,
    /// Belch: only once the user has eaten a berry this battle (`ateBerry`).
    UserAteBerry,
    /// Snore, Sleep Talk: only while the user is asleep or has Comatose (`source.status ===
    /// 'slp' || source.hasAbility('comatose')`).
    UserAsleep,
}

/// Rollout / Ice Ball: the fifth hit ends the chain (`hitCount < 5` keeps it going).
pub const ROLLING_MAX_HITS: u8 = 5;

/// How long a Heal Block `move` inflicts lasts (Showdown `durationCallback`): 5 turns unless the
/// move says otherwise.
pub fn heal_block_turns(behavior: &MoveBehavior) -> u8 {
    behavior.heal_block_turns.unwrap_or(5)
}

/// A move's `onHit` that is also its `onAfterSubDamage` (`MoveBehavior::hit_or_sub`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitOrSubEffect {
    /// Steel Roller: the terrain ends.
    ClearTerrain,
    /// Core Enforcer (Gen 7-8): a target that has already moved this turn has its ability
    /// suppressed (`BattleContext::core_enforcer`).
    SuppressAbilityOfMoved,
    /// Flame Burst (Gen 5-7): the target's adjacent allies lose 1/16 of their max HP
    /// (`BattleContext::flame_burst`).
    SplashAdjacentAllies,
}

/// A move's own `onTryHit` refusing it (`-fail`), as data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetRule {
    /// Yawn: the target has no major status (nor sleep immunity, which nothing gives).
    TargetUnstatused,
    /// Gen 4 Embargo (the gen4 mod's `onTryHit`): not on a Pokémon whose ability is Multitype
    /// or that holds a Griseous Orb.
    ItemBoundTarget,
    /// Gastro Acid: not on an ability that cannot be suppressed (`cantsuppress`); a target
    /// holding Ability Shield blocks it (`-block`).
    SuppressibleAbility,
    /// Gen 2 Roar, Whirlwind (the gen2 mod's `onTryHit`): only as the turn's last action — no
    /// move left in the queue (DESIGN.md §15.17).
    UserMovesLast,
}

/// Showdown `onTryImmunity`: the target is immune (`-immune`) unless this holds — a hit step of
/// its own, placed by the generation (`HitRules::move_immunity_after_try_hit`; Gen 3 reports it
/// with the type immunity, Gen 4 after the accuracy check).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TryImmunity {
    /// Endeavor: the user has less HP than the target.
    UserHpBelowTarget,
    /// Dream Eater: the target is asleep (or Comatose); Gen 1-4 not behind a Substitute
    /// (`HitRules::dream_eater_substitute_immune`).
    TargetAsleep,
    /// Synchronoise: the target shares one of the user's types.
    SharesUserType,
    /// Attract, Captivate: one of the two is male and the other female.
    OppositeGender,
    /// Octolock (`getImmunity('trapped', target)`): no Ghost type from Gen 6
    /// (`ghost_escapes_trapping`).
    Trappable,
    /// Trick, Switcheroo: the target does not have Sticky Hold (`hasAbility('stickyhold')`).
    NoStickyHold,
    /// Worry Seed: the target's ability is neither Truant nor Insomnia already (`target.ability`,
    /// suppressed or not).
    NotTruantOrInsomnia,
    /// Leech Seed: the target is not a Grass type (`!target.hasType('Grass')`) — a hit step, so
    /// a Grass target stops the move before its accuracy check where the generation checks the
    /// move's immunity first (a Gen 2 Lock-On on it stays, R-M8-107).
    NotGrass,
}

/// A move's own base power formula (Showdown `basePowerCallback`), evaluated by
/// `engine::formula_power`; per-generation constants live in `DamageRules`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerFormula {
    /// Hidden Power (Gen 2-5 `basePowerCallback`): the user's Hidden Power power.
    HiddenPower,
    /// Beat Up: Gen 5+ `5 + ⌊base Attack / 10⌋` of the hit's member; Gen 2-4 its base power.
    BeatUp,
    /// Echoed Voice: `base × the Echoed Voice multiplier` while the condition lasts.
    Echoed,
    /// Round: doubled when another Round moved this action up the queue (Showdown
    /// `move.sourceEffect === 'round'`).
    DoubledWhenPrioritized,
    /// Triple Kick (10), Triple Axel (20): `step × hit` (Showdown `move.hit`, 1 on the first).
    PerHit(u16),
    /// Eruption, Water Spout, Dragon Energy: `base × HP / max HP`.
    UserHpScaled,
    /// Flail, Reversal: the user's HP in bands (`DamageRules::hp_bands`).
    UserHpBands,
    /// Electro Ball: `[40, 60, 80, 120, 150][min(⌊user speed / target speed⌋, 4)]`.
    SpeedRatioBands,
    /// Gyro Ball: `min(150, ⌊25 × target speed / user speed⌋ + 1)`.
    InverseSpeedRatio,
    /// Stored Power, Power Trip: `base + 20 × the user's positive stages`.
    UserPositiveBoosts,
    /// Punishment: `min(200, 60 + 20 × the target's positive stages)`.
    TargetPositiveBoosts,
    /// Crush Grip, Wring Out (120), Hard Press (100): the target's HP scaled
    /// (`DamageRules::target_hp_power`).
    TargetHpScaled { max: u16 },
    /// Hex, Infernal Parade: doubled against a statused target.
    DoubledAgainstStatus,
    /// Pursuit: doubled against a Pokémon switching out (`beingCalledBack || switchFlag`).
    DoubledAgainstSwitching,
    /// Rollout, Ice Ball: `base × 2^hits` of the chain so far, doubled after Defense Curl.
    Rolling,
    /// Fury Cutter (§15.18): the chain's multiplier (`FuryCutterRules`) — Gen 5+ `base ×
    /// multiplier` up to 160, Gen 3-4 `base × 2^(count − 1)`, Gen 2 the base (its doubling is the
    /// damage's).
    FuryCutter,
    /// Rising Voltage: doubled in Electric Terrain against a grounded target.
    DoubledInElectricTerrain,
    /// Return: `⌊happiness × 10 / 25⌋`.
    Happiness,
    /// Frustration: `⌊(255 − happiness) × 10 / 25⌋`.
    Unhappiness,
    /// Trump Card: by the PP its slot has left once this use is paid (0 → 200, 1 → 80, 2 → 60,
    /// 3 → 50, else 40).
    PpLeftBands,
    /// Water Shuriken: 5 more for Greninja-Ash with Battle Bond.
    AshGreninjaBonus,
    /// Spit Up: 100 per Stockpile layer.
    StockpileLayers,
    /// Wake-Up Slap (a sleeping or Comatose target), Smelling Salts (a paralysed one): doubled.
    DoubledAgainst(crate::state::NonVolatileStatus),
    /// Low Kick, Grass Knot: the target's weight in bands.
    TargetWeightBands,
    /// Heavy Slam, Heat Crash: the user's weight against the target's.
    WeightRatioBands,
    /// Acrobatics: doubled when the user holds no item.
    DoubledWithoutItem,
    // Event history (DESIGN.md §22.8).
    /// Payback: doubled once the target has moved this turn — it is not about to move and,
    /// unless `DamageRules::newcomer_counts_as_moved`, did not just switch in.
    DoubledIfTargetMoved,
    /// Bolt Beak, Fishious Rend: doubled while the target has yet to move (it is about to,
    /// or just switched in).
    DoubledIfTargetYetToMove,
    /// Revenge, Avalanche: doubled when the target damaged the user this turn.
    DoubledIfDamagedByTarget,
    /// Assurance: doubled when the target lost HP this turn.
    DoubledIfTargetHurt,
    /// Stomping Tantrum, Temper Flare: doubled when the user's move failed last turn.
    DoubledAfterFailure,
    /// Rage Fist: `min(350, 50 + 50 × the hits the user has taken)`.
    TimesAttacked,
    /// Last Respects: `50 + 50 × the user's side's faints`.
    FaintedAllies,
}

/// A move's own BasePower chain participant (Showdown `onBasePower`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerBoost {
    pub condition: PowerCondition,
    /// 4096-based.
    pub modifier: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerCondition {
    /// Facade: the user has a status other than sleep.
    UserStatusedAwake,
    /// Brine: the target is at half HP or below.
    TargetAtHalfHp,
    /// Venoshock, Barb Barrage: the target is poisoned or badly poisoned.
    TargetPoisoned,
    /// Collision Course, Electro Drift: the hit is super effective.
    SuperEffective,
    /// Psyblade: Electric Terrain is up.
    ElectricTerrain,
    /// Expanding Force: this terrain is up and the user is grounded.
    GroundedInTerrain(crate::state::TerrainKind),
    /// Retaliate: a Pokémon on the user's side fainted last turn.
    AllyFaintedLastTurn,
    /// Lash Out: the user's stats were lowered this turn.
    UserStatsLoweredThisTurn,
    /// Fusion Flare / Fusion Bolt: the turn's last successful move is the partner move.
    AfterMove(MoveId),
    /// Solar Beam: rain, sandstorm or snow (anything but sun) is up.
    WeakeningWeather,
    /// Grav Apple: this pseudo-weather (Gravity) is up.
    FieldCondition(crate::state::FieldConditionKind),
    /// Gen 6+ Knock Off: the target holds an item its own `onTakeItem` would let this move take
    /// (Showdown `singleEvent('TakeItem')` on the item alone, so Sticky Hold does not stop it).
    TargetItemTakable(MoveId),
}

/// How the weather changes a move's accuracy (Showdown `onModifyMove`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherAccuracy {
    /// Thunder, Hurricane: never miss in rain, 50 % in sun.
    RainSureSunHalf,
    /// Bleakwind / Wildbolt / Sandsear Storm: never miss in rain.
    RainSure,
    /// Blizzard: never misses in hail / snow.
    SnowSure,
}

/// A healing move whose amount follows the weather (Showdown `onHit`); the amounts are the
/// generation's `ConditionRules::weather_heal`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherHeal {
    /// Moonlight, Morning Sun, Synthesis: more in sun, less in any other weather.
    Sunlight,
    /// Shore Up: more in a sandstorm.
    Sand,
}

impl MoveBehavior {
    /// Every Showdown callback some component of these behavior stands for.
    pub fn covered_callbacks(&self) -> Vec<&'static str> {
        effects::covered_callbacks(COMPONENTS, self)
    }

    /// These behavior without the components none of whose callbacks `declared` lists.
    pub fn restricted_to(self, declared: &[String]) -> Self {
        effects::restricted_to(COMPONENTS, self, declared)
    }
}
