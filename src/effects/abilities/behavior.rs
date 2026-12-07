//! `AbilityBehavior`: an ability's typed behavior, the handlers it holds and the data its
//! fields take (DESIGN.md §25.1).

use super::berserk::HalfHpBoosts;
use super::boosts::{
    AbilityBoost, AccuracyBoost, DamageBoost, DamageTaken, MoveEdit, OffenseBoost, SpeedBoost,
    WeatherReaction, WeightModifier,
};
use super::components::COMPONENTS;
use super::forme::SelfForme;
use super::forme_ability::AbsorbingForme;
use crate::effects;
use crate::effects::moves::BasePowerChainHandler;
use crate::effects::{ResidualParticipant, SwitchHandler};
use crate::engine::{
    BattleContext, DamageResolutionHandler, DamagingHitReactionHandler, EffectSource,
    ModifyStatChangeHandler, OffensiveStatContext, OrderedHandler, TryHitContext, TryHitResult,
    TrySetStatusContext, TrySetStatusResult, TryStatChangeHandler,
};
use crate::ids::PokemonId;
use crate::state::NonVolatileStatus;

pub type TryHitHandler = for<'a> fn(&mut TryHitContext<'a>) -> TryHitResult;
pub type TrySetStatusHandler = for<'a> fn(&TrySetStatusContext<'a>) -> TrySetStatusResult;
pub type AfterSetStatusHandler =
    for<'a> fn(&mut BattleContext<'a>, PokemonId, NonVolatileStatus, EffectSource);
/// Showdown `onAfterBoost`: (holder, the stat change that just moved one of its stages).
pub type AfterBoostHandler =
    for<'a> fn(&mut BattleContext<'a>, PokemonId, crate::engine::StatChangeRequest);
/// Showdown `onAnyAfterSetStatus`: (holder, the Pokémon that got the status, status, source).
pub type AnyAfterSetStatusHandler =
    for<'a> fn(&mut BattleContext<'a>, PokemonId, PokemonId, NonVolatileStatus, EffectSource);
/// Showdown `onSideConditionStart`: (holder, the condition that just started on its side).
pub type SideConditionStartHandler =
    for<'a> fn(&mut BattleContext<'a>, PokemonId, crate::state::SideConditionKind);
/// Showdown `onAllyTryHitSide`: (holder, the partner using the move, the move) — a move aimed
/// at the holder's own side by one of its partners.
pub type AllyTryHitSideHandler =
    for<'a> fn(&mut BattleContext<'a>, PokemonId, PokemonId, &crate::dex::ResolvedMove);
/// Showdown `onHit` / `onAfterSubDamage` of the target of a move: (holder, the move's user,
/// whether the hit was a critical hit).
pub type TargetHitHandler = for<'a> fn(&mut BattleContext<'a>, PokemonId, PokemonId, bool);
/// Showdown `onTryBoost` ahead of every other TryBoost handler (Guard Dog's priority 2): `true`
/// when the handler took the change over (the change is refused).
pub type TryBoostFirstHandler =
    for<'a> fn(&mut BattleContext<'a>, crate::engine::StatChangeRequest) -> bool;
/// Showdown `onSourceTryHeal`: a heal about to be taken off the holder (a drain, Leech Seed,
/// Strength Sap); `true` when the handler took it over (the heal is 0).
pub type SourceTryHealHandler =
    for<'a> fn(&mut BattleContext<'a>, crate::engine::DrainedHeal) -> bool;
/// Showdown `onAnyFaint`: (holder, who fainted and how) — asked of the active Pokémon as
/// `faintMessages` reaches a faint.
pub type AnyFaintHandler = for<'a> fn(&mut BattleContext<'a>, PokemonId, crate::state::FaintCause);
/// Showdown `onAllyFaint`: (holder, who fainted and how) — asked of the fainted Pokémon's allies
/// on the field in the same `Faint` event.
pub type AllyFaintHandler = for<'a> fn(&mut BattleContext<'a>, PokemonId, crate::state::FaintCause);
/// Showdown `onSourceAfterFaint`: (holder, the last faint of the batch, which the holder caused,
/// how many fainted in it — `length`).
pub type SourceAfterFaintHandler =
    for<'a> fn(&mut BattleContext<'a>, PokemonId, crate::state::FaintCause, i8);
/// Showdown `onSourceTryPrimaryHit`: the holder's move is about to strike `target`
/// (Gulp Missile's Surf; DESIGN.md §43.4).
pub type SourceTryPrimaryHitHandler =
    for<'a> fn(&mut BattleContext<'a>, PokemonId, PokemonId, &crate::dex::ResolvedMove);

/// Showdown `onModifyAtk` / `onModifySpA`: the 4096-based `chainModify` the handler adds to
/// the attacking stat's chain, if any.
pub type ModifyOffenseHandler = for<'a> fn(&mut OffensiveStatContext<'a>) -> Option<u32>;

/// The place of an `onDamagingHit` without `onDamagingHitOrder` (Gooey, Cotton Down): after
/// every ordered reaction (Showdown sorts a missing order last).
pub(crate) const UNORDERED_REACTION: i16 = i16::MAX;

/// A random reaction to a hit that reached the holder's HP, after the ordered ones (Showdown
/// `onDamagingHit` without an order). Data: the hit sequence rolls it and the replay reads it
/// from the table (`engine::effect_spore_roll`, `engine::cursed_body_rolls`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitReaction {
    /// Effect Spore: a contact hit may put the attacker to sleep, paralyse or poison it
    /// (`HitRules::effect_spore`).
    EffectSpore,
    /// Cursed Body: 3 in 10 to Disable the move that hit, unless the attacker already has a
    /// Disable or the move is Struggle.
    CursedBody,
    /// Cute Charm: a contact hit may infatuate the attacker (`StatusLifecycleRules::
    /// contact_status_chance`, as Static; Gen 3-4 a hit that dealt damage) — rolled before the
    /// infatuation checks the two genders.
    CuteCharm,
}

/// Showdown `onSourceDamagingHit` as data (Poison Touch, Toxic Chain): a hit the holder deals
/// has a 3 in 10 chance to inflict `status` on its target — never on one whose Shield Dust or
/// Covert Cloak keeps secondaries off (`engine::shields_secondaries`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DealtHitStatus {
    pub status: NonVolatileStatus,
    /// Poison Touch needs a contact move; Toxic Chain does not.
    pub contact_only: bool,
}

/// Forecast's formes (DESIGN.md §43.2): the holding species' forme for each weather, its own
/// otherwise (Castform-Sunny / -Rainy / -Snowy, whose numbers are the base forme's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Forecast {
    pub holder: crate::ids::SpeciesId,
    pub sun: crate::ids::SpeciesId,
    pub rain: crate::ids::SpeciesId,
    pub snow: crate::ids::SpeciesId,
}

#[derive(Clone, Copy, Default)]
pub struct AbilityBehavior {
    /// The holder entered the field (Intimidate, the weather setters).
    /// Showdown: `onStart`.
    pub switch_in: Option<SwitchHandler>,
    /// Showdown `onSwitchInPriority`: where `switch_in` sorts among the switch-in handlers from
    /// Gen 5 (`SwitchInOrder::ByPriority`; Unnerve, As One: 1; Costar, Hospitality,
    /// Protosynthesis, Quark Drive: -2). Data with the handler, not a callback of its own.
    pub switch_in_priority: i8,
    /// Showdown `onSwitchIn` alone (Imposter): run as the holder enters the field, never as a
    /// new or restored ability starts on it.
    pub entry: Option<SwitchHandler>,
    /// Illusion: `onBeforeSwitchIn` picks the disguise (`BattleContext::take_disguise`); its
    /// `onEnd` lifts it (`BattleContext::end_illusion`), `onFaint` drops it silently.
    pub illusion: bool,
    pub try_hit: Option<TryHitHandler>,
    /// Magic Bounce (`onTryHit`, priority 1): a reflectable move aimed at the holder is used
    /// again against its user (DESIGN.md §42.8). Read by `MovePipeline::reflect_move`.
    pub magic_bounce: bool,
    /// Dancer (Showdown's `runMove`, no callback of its own): a dance another Pokémon used is
    /// danced along by the holder, slowest first (DESIGN.md §42.9).
    pub dancer: bool,
    pub try_set_status: Option<TrySetStatusHandler>,
    pub after_set_status: Option<AfterSetStatusHandler>,
    pub modify_offense: Option<OrderedHandler<ModifyOffenseHandler>>,
    /// `modify_offense` rounds the stat itself (Showdown `return this.modify(atk, 1.5)`: Hustle)
    /// rather than `chainModify`: from Gen 5 the other participants' chain applies to what it
    /// leaves, not to the stat with it in (R-M10-65). Gen 3-4's formula takes every modifier
    /// in turn anyway.
    pub offense_on_stat: bool,
    /// Showdown `onBasePower` as data (Iron Fist, Tough Claws; Gen 3-4 Blaze).
    pub base_power_boost: Option<AbilityBoost>,
    /// Showdown `onModifyAtk` / `onModifySpA` as data (Guts; Steelworker; Gen 5+ Blaze).
    pub offense_boost: Option<OffenseBoost>,
    /// Guts: a burned holder's physical damage is not halved (Showdown's `!hasAbility('guts')`
    /// in the damage formula: no callback).
    pub ignores_burn_drop: bool,
    /// Showdown `onImmunity` for a weather: no residual damage from it (Sand Force: sandstorm).
    pub weather_immunity: Option<crate::state::WeatherKind>,
    /// Showdown `onModifyDamage` as data: a ModifyDamage chain participant (Sniper, Tinted Lens).
    pub damage_boost: Option<DamageBoost>,
    /// Showdown `onModifySTAB`: the holder's STAB (Adaptability: ×2).
    pub stab_modifier: Option<crate::rules::Fraction>,
    /// Showdown `onSourceModifyDamage`: the damage the holder takes (Filter, Multiscale …).
    pub damage_taken: Option<DamageTaken>,
    /// Showdown `onSourceModifyAtk` + `onSourceModifySpA`: the attacking stat of a move aimed at
    /// the holder (Thick Fat, Heatproof: ×0.5).
    pub foe_offense: Option<AbilityBoost>,
    /// Showdown `onSourceBasePower`: the power of a move aimed at the holder (Gen 3-4 Thick Fat).
    pub foe_base_power: Option<AbilityBoost>,
    /// Showdown `onModifyDef`: the holder's Defense (Marvel Scale, Fur Coat).
    pub defense_boost: Option<AbilityBoost>,
    /// Showdown `onDamage` halving the residual damage of this status (Heatproof: burn).
    pub halves_status_damage: Option<NonVolatileStatus>,
    /// Showdown `onSourceModifyAccuracy`: the accuracy of the holder's moves (Compound Eyes,
    /// Hustle).
    pub accuracy_boost: Option<AccuracyBoost>,
    /// Showdown `onModifyAccuracy`: the accuracy of moves aimed at the holder (Sand Veil, Snow
    /// Cloak, Tangled Feet).
    pub evasion_boost: Option<AccuracyBoost>,
    /// Showdown `onAnyModifyAccuracy`: the accuracy of the holder's side's moves, 4096-based
    /// (Victory Star, Gen 5+).
    pub ally_accuracy_boost: Option<u32>,
    /// Wonder Skin (`onModifyAccuracy`, priority 10): a status move aimed at the holder has
    /// this accuracy, before any other modifier.
    pub status_accuracy: Option<u8>,
    /// No Guard (`onAnyInvulnerability`, `onAnyAccuracy`): every move the holder uses or is
    /// aimed at hits, a semi-invulnerable target included.
    pub no_guard: bool,
    /// Showdown `onBasePower` on the user's ability (Technician, priority 30).
    pub base_power: Option<OrderedHandler<BasePowerChainHandler>>,
    /// Showdown `onAllyBasePower` (Power Spot, Battery, priority 22): a participant in a
    /// partner's BasePower chain, never the holder's own.
    pub ally_base_power: Option<OrderedHandler<BasePowerChainHandler>>,
    /// Showdown `onAllyBasePower` as data, for the holder's own moves and its partners' (Steely
    /// Spirit: Steel ×1.5, priority 22).
    pub team_base_power: Option<AbilityBoost>,
    /// Showdown `onAnyBasePower` (Dark Aura, Fairy Aura, priority 20): a damaging move of this
    /// type, whoever uses it, gets `AURA_BOOST` — `AURA_BROKEN` while an Aura Break is active —
    /// once, however many holders are active. Its `onStart` only announces it.
    pub aura: Option<crate::dex::PokemonType>,
    /// Aura Break (`onAnyTryPrimaryHit`): the auras weaken moves instead. Its `onStart` only
    /// announces it.
    pub aura_break: bool,
    /// Showdown `onAnyModifyAtk` / `onAnyModifyDef` / `onAnyModifySpA` / `onAnyModifySpD` (the
    /// Ruin abilities, priority 0): that stat of every Pokémon without this ability is `RUIN` in
    /// a damage calculation, once however many holders are active. Its `onStart` only announces
    /// it.
    pub ruin: Option<crate::state::Stat>,
    /// Showdown `onAnyModifyDamage` for hits on the holder's partners (Friend Guard 3072 =
    /// ×0.75), 4096-based, chained into ModifyDamage.
    pub ally_damage_modifier: Option<u32>,
    /// Reaction to a hit that reached the holder's HP; the priority is Showdown's
    /// `onDamagingHitOrder` (abilities 1, items 2; none: `UNORDERED_REACTION`, last).
    /// Showdown: `onDamagingHit`.
    pub damaging_hit_reaction: Option<OrderedHandler<DamagingHitReactionHandler>>,
    /// The Resolve stage of a DamageRequest; the priority is the execution order, lowest
    /// first: Magic Guard 0, Sturdy 30, Focus Sash 40 (Showdown's `onDamagePriority` negated).
    /// Showdown: `onDamage`.
    pub damage_resolution: Option<OrderedHandler<DamageResolutionHandler>>,
    /// ChangeBoost stage of a stat change (Contrary, Simple).
    pub modify_stat_change: Option<ModifyStatChangeHandler>,
    /// Showdown `onModifyBoost` (Gen 4 Simple): the holder's stages count double wherever they
    /// are read (`engine::stats::read_stage`, the accuracy check), not as they change.
    pub doubles_read_stages: bool,
    /// TryBoost stage of a stat change (Clear Body).
    pub try_stat_change: Option<TryStatChangeHandler>,
    /// Showdown `onModifyMove` as data (Keen Eye, Scrappy, Long Reach, Skill Link …).
    pub move_edit: Option<MoveEdit>,
    /// Parental Bond (`onPrepareHit`): the holder's move strikes twice (`engine::prepared_move`).
    /// Its `onSourceModifySecondaries` only concerns Secret Power.
    pub parental_bond: bool,
    /// Gorilla Tactics (`onModifyMove`, `onDisableMove`, `onBeforeMove`): the first move the
    /// holder uses after coming in, Struggle aside, locks it in (`AbilityState::choice_lock`,
    /// which `onStart` / `onEnd` clear: coming in starts it over); the request offers no other
    /// and BeforeMove refuses one (`-fail`, no PP).
    pub choice_lock: bool,
    /// Gorilla Tactics' `onModifyAtk`: `if (pokemon.volatiles['dynamax']) return;` — its Attack
    /// boost does not apply while the holder is Dynamaxed (DESIGN.md §44.5).
    pub boost_suspended_by_dynamax: bool,
    /// Showdown `onModifyWeight` (Heavy Metal ×2 at priority 1, Light Metal ½ truncated).
    pub weight_modifier: Option<WeightModifier>,
    /// Rock Head (`onDamage` returning null for `recoil`): a move's recoil does not reach the
    /// holder; Struggle's, an HP cost, still does.
    pub blocks_recoil: bool,
    /// Unaware (`onAnyModifyBoost`): the holder's moves read the target's Defense, Special
    /// Defense and evasion at stage 0; a move aimed at the holder reads its user's Attack,
    /// Defense, Special Attack and accuracy at stage 0 (`engine::unaware_ignores`).
    pub unaware: bool,
    /// Mirror Armor (its `onTryBoost`): a drop another Pokémon causes is refused and sent back
    /// to that Pokémon, when it still stands on the field — never a drop Mirror Armor itself
    /// sent (`effect.name === 'Mirror Armor'`).
    pub reflects_stat_drops: bool,
    /// Showdown `onTryAddVolatile` returning `null` for these volatiles: they are never added
    /// to the holder (Inner Focus: flinch). The move that tried still rolled its chance.
    pub blocks_volatiles: &'static [crate::state::VolatileConditionKind],
    /// Showdown `onFlinch` (Steadfast): a flinch that stops the holder's move raises this stat
    /// by one stage.
    pub flinch_boost: Option<crate::state::Stat>,
    /// Showdown `onModifySecondaries` (Shield Dust): a move hitting the holder loses its
    /// target-directed secondaries, which then roll nothing; user-directed ones stay.
    pub shields_secondaries: bool,
    /// Effect Spore, Cursed Body (`HitReaction`).
    /// Showdown: `onDamagingHit`.
    pub hit_reaction: Option<HitReaction>,
    /// Poison Touch, Toxic Chain (`DealtHitStatus`).
    /// Showdown: `onSourceDamagingHit`.
    pub dealt_hit_status: Option<DealtHitStatus>,
    /// Showdown `onAnyRedirectTarget` (Gen 3 Lightning Rod: `onFoeRedirectTarget`): single-target
    /// moves of this type are pulled onto the holder in doubles (Lightning Rod: Electric, Storm
    /// Drain: Water).
    pub redirect_type: Option<crate::dex::PokemonType>,
    /// Runs after this ability's `try_hit` refused a move: Lightning Rod / Storm Drain raise
    /// Special Attack, Water Absorb / Volt Absorb restore HP.
    /// Showdown: part of `onTryHit`.
    pub absorb_reaction: Option<AbsorbReactionHandler>,
    /// Static / Flame Body / Poison Point: a contact hit that reached the holder's HP may
    /// status the attacker (`StatusLifecycleRules::contact_status_chance`, a `ContactReaction`
    /// decision). Data, not a function: the hit sequence rolls and applies it, and the replay
    /// can tell from the table that a decision is due.
    pub contact_status: Option<NonVolatileStatus>,
    /// Shed Skin, Speed Boost: take part in the residual schedule.
    /// Showdown: `onResidual`.
    pub residual: Option<ResidualParticipant>,
    /// The holder is about to leave by a switch, not a faint (Natural Cure).
    /// Showdown: `onSwitchOut`.
    pub switch_out: Option<SwitchHandler>,
    /// Showdown `onDragOut` returning null (Suction Cups): Roar / Whirlwind / Dragon Tail / Red
    /// Card cannot force the holder out.
    pub blocks_drag_out: bool,
    /// Serene Grace (Showdown `onModifyMove`): every secondary chance is multiplied.
    pub secondary_chance_multiplier: Option<u16>,
    /// Infiltrator (Showdown `onModifyMove`: `move.infiltrates`): the holder's moves go through
    /// screens, a foe's Mist and Safeguard, and from Gen 6 a Substitute
    /// (`engine::infiltrates`).
    pub infiltrates: bool,
    /// Quark Drive (`onStart`, `onTerrainChange`, `onEnd`): the `quarkdrive` volatile while
    /// Electric Terrain lasts (`BattleContext::quark_drive`).
    pub quark_drive: bool,
    /// Showdown `onModifySpe` as data (Surge Surfer: ×2 in Electric Terrain; Chlorophyll …).
    pub speed_boost: Option<SpeedBoost>,
    /// Air Lock, Cloud Nine (`suppressWeather`; `onSwitchIn`, `onStart`, `onEnd` tell the
    /// `WeatherChange` listeners): the weather is suppressed while the holder is active
    /// (`engine::weather`).
    pub suppresses_weather: bool,
    /// Showdown `onWeather` as data (Dry Skin, Rain Dish, Ice Body, Solar Power, Gen 4
    /// Hydration), in the weather's upkeep, before its chip.
    pub weather_reactions: &'static [WeatherReaction],
    /// Protosynthesis (`onStart`, `onWeatherChange`, `onEnd`): the `protosynthesis` volatile
    /// while the sun is up (`BattleContext::protosynthesis`).
    pub protosynthesis: bool,
    /// Damp (`onAnyTryMove`, `onAnyDamage`): while the holder is active, no Pokémon's
    /// Explosion, Self-Destruct, Misty Explosion or Mind Blown goes ahead
    /// (`MoveBehavior::stopped_by_damp`), and Aftermath deals nothing.
    pub damp: bool,
    /// Overcoat (Showdown `onImmunity` sandstorm / hail / powder + `onTryHit` for powder
    /// moves): no weather chip, and powder moves are refused from Gen 6.
    pub weather_and_powder_immune: bool,
    /// Showdown `onModifyCritRatio` (Super Luck +1).
    pub crit_ratio_boost: u8,
    /// Showdown `onCriticalHit: false` (Battle Armor, Shell Armor): the roll still happens,
    /// the hit is never critical.
    pub blocks_critical_hit: bool,
    /// Sturdy's `onTryHit`: one-hit KO moves do not affect the holder (`-immune`).
    pub ohko_immune: bool,
    /// Showdown `onFractionalPriority` (Stall, Quick Draw).
    pub fractional_priority: Option<crate::effects::FractionalPriority>,
    /// Showdown `onModifyPriority` (Prankster, Gale Wings, Triage).
    pub modify_priority: Option<crate::effects::PriorityBoost>,
    /// Showdown `onModifyType` (Gen 4-6 Normalize: `onModifyMove`): the holder's moves change
    /// type (`engine::modified_move`).
    pub modify_type: Option<TypeChange>,
    /// Showdown `onBasePower` on `typeChangerBoosted`: a move whose type this ability changed
    /// gets `DamageRules::type_change_boost`.
    pub type_change_boost: bool,
    /// Showdown `onAnyAfterSetStatus` (Poison Puppeteer): after a status is set on any
    /// Pokémon, once the target's own `after_set_status` has run.
    pub any_after_set_status: Option<AnyAfterSetStatusHandler>,
    /// Merciless (`onModifyCritRatio`): the holder's hits on a poisoned target are critical
    /// (the ratio becomes 5).
    pub crit_against_poisoned: bool,
    /// Emergency Exit, Wimp Out (`onEmergencyExit`): once the holder's HP falls from above half
    /// to half or less, it switches out (`BattleContext::emergency_exit`).
    pub emergency_exit: bool,
    /// Showdown `onAfterBoost` (Rattled from Gen 8): after one of the holder's stages moved.
    pub after_boost: Option<AfterBoostHandler>,
    /// Showdown `onAfterEachBoost` (Defiant, Competitive): after each of the holder's stages
    /// moved, right after that one stat (before the rest of a multi-stat change).
    pub after_each_boost: Option<AfterBoostHandler>,
    /// Showdown `onAnyFaint` (Soul-Heart): a Pokémon fainted (`BattleContext::faint_event`).
    pub any_faint: Option<AnyFaintHandler>,
    /// Showdown `onAllyFaint` (Receiver, Power of Alchemy): an ally fainted
    /// (`BattleContext::faint_event`).
    pub ally_faint: Option<AllyFaintHandler>,
    /// Showdown `onSetStatus` refusing these statuses to the holder, whoever causes them
    /// (Immunity, Pastel Veil: poison; Insomnia, Vital Spirit: sleep; Limber: paralysis; Water
    /// Veil, Water Bubble, Thermal Exchange: burn — DESIGN.md R270).
    pub blocks_statuses: &'static [NonVolatileStatus],
    /// Shields Down (`onSetStatus`, `onTryAddVolatile`, DESIGN.md §43.4): while the holder
    /// battles as this species (its Meteor forme) it takes none of these statuses or volatiles.
    pub in_forme_blocks: Option<FormeGuard>,
    /// Showdown `onImmunity` (`runStatusImmunity`, ahead of every `SetStatus` /
    /// `TryAddVolatile` handler): Magma Armor's freeze, Oblivious's infatuation.
    pub status_immunity: Option<StatusImmunity>,
    /// Showdown `onUpdate` curing the holder (`BattleContext::run_update`).
    pub update: Option<AbilityUpdate>,

    /// Showdown `onAnySwitchIn` and its priority (Pastel Veil: its `onStart` again, 0;
    /// Opportunist −3), after any Pokémon's switch-in handlers of a higher priority
    /// (`BattleEngine::run_any_switch_in`).
    pub any_switch_in: Option<(i8, SwitchHandler)>,
    /// Showdown `onFoeAfterBoost` (Opportunist): after a foe's stage changed, with what changed.
    pub foe_after_boost: Option<crate::effects::items::ItemAfterBoostHandler>,
    /// Showdown `onAnyAfterMove` (Opportunist): after any Pokémon's move
    /// (`MovePipeline::any_after_move`).
    pub any_after_move: Option<SwitchHandler>,
    /// Showdown `onAnyAfterTerastallization` (Opportunist): after any Pokémon Terastallized
    /// (`BattleEngine::run_after_terastallization`, DESIGN.md §44.6).
    pub any_after_terastallization: Option<SwitchHandler>,
    /// Showdown `onAnyAfterMega` (DESIGN.md §44.3): the same handler as `onAnyAfterMove` for
    /// Opportunist (the raises kept while the foe Mega Evolves are copied).
    pub any_after_mega: Option<SwitchHandler>,
    /// Showdown `onAfterTerastallization` (Teraform Zero): the holder Terastallized
    /// (`BattleEngine::run_after_terastallization`, DESIGN.md §44.6).
    pub after_terastallization: Option<SwitchHandler>,
    /// Dazzling, Queenly Majesty, Armor Tail (`onFoeTryMove`): a foe's move of raised priority
    /// aimed at the holder's side (or Perish Song, Flower Shield, Rototiller) fails
    /// (`engine::priority_guard`).
    pub blocks_priority_moves: bool,
    /// Own Tempo's `onHit`: a move whose `volatileStatus` is confusion is announced as refused
    /// (`-immune|p|confusion`); the confusion itself is its `blocks_volatiles`.
    pub announces_blocked_confusion: bool,
    /// Trace (`onStart`, `onUpdate`): it copies a foe's ability as it comes in, and at every
    /// `Update` while it found none (`BattleContext::start_trace`). One component for both: the
    /// gen3 data has no `onUpdate`, but the Gen 3 cartridge looks again too (issues.md I83).
    pub trace: bool,
    /// Showdown `onSourceAfterFaint` (Moxie, Beast Boost): Pokémon fainted, the last of them to
    /// the holder (`BattleContext::after_faint`).
    pub source_after_faint: Option<SourceAfterFaintHandler>,
    /// Showdown `onSideConditionStart` (Wind Power, Wind Rider): a side condition started on
    /// the holder's side (`BattleContext::side_condition_started`).
    pub side_condition_start: Option<SideConditionStartHandler>,
    /// Showdown `onAllyTryHitSide` (Sap Sipper): a partner's move aimed at the holder's side.
    pub ally_try_hit_side: Option<AllyTryHitSideHandler>,
    /// Showdown `onHit` (Anger Point): a damaging hit on the holder's HP, after the move's own
    /// `onHit` (`runMoveEffects`' `runEvent('Hit')`), before the secondaries.
    pub on_hit: Option<TargetHitHandler>,
    /// Showdown `onAfterSubDamage` (Gen 4 Anger Point): a hit the holder's Substitute took,
    /// after its recoil and drain.
    pub after_sub_damage: Option<TargetHitHandler>,
    /// Klutz: the holder's item has no effect (`engine::held_item`), but for one Showdown marks
    /// `ignoreKlutz`. Its `onStart` sends `End` to the item, which no implemented item answers.
    pub suppresses_own_item: bool,
    /// Sticky Hold (`onTakeItem`): the holder's item is not taken by another, nor knocked off
    /// (`BattleContext::take_item`; Gen 5+ a fainted holder's or a Sticky Barb aside,
    /// `ItemTransferRules::sticky_hold_spares_fainted_or_barb`).
    pub sticky_hold: bool,
    /// Gen 4 Multitype (the gen4 mod's `onTakeItem: false`): the holder's item is never taken.
    pub keeps_item: bool,
    /// Gen 4 Multitype (`onSetAbility: false`): the holder's ability is never changed
    /// (DESIGN.md §43.4).
    pub refuses_ability_change: bool,
    /// Unburden (`onTakeItem`, `onAfterUseItem`, `onEnd`): an attempt to take the holder's item,
    /// or its own use of it, gives it the `unburden` volatile, which doubles its Speed while it
    /// holds nothing; the volatile goes as the holder leaves.
    pub unburden: bool,
    /// Magician (`onAfterMoveSecondarySelf`): after its damaging move, an empty-handed holder
    /// takes the item of the first Pokémon it hit, fastest first (`BattleContext::magician`).
    pub magician: bool,
    /// Pickpocket (`onAfterMoveSecondary`): an empty-handed holder takes the item of the
    /// Pokémon whose contact move hit it (`BattleContext::pickpocket`).
    pub pickpocket: bool,
    /// Symbiosis (`onAllyAfterUseItem`): once a partner uses up its item, the holder hands it
    /// its own (`BattleContext::after_use_item`).
    pub symbiosis: bool,
    /// Showdown `onTryBoost` at `onTryBoostPriority` 2 (Guard Dog): a change to the holder's
    /// stages, capped, before the item's and the other abilities' TryBoost.
    pub try_boost_first: Option<TryBoostFirstHandler>,
    /// Showdown `onEnd` that ends a volatile the ability started (Flash Fire's `flashfire`). An
    /// ability ends here only as its holder leaves the field, which ends the volatile anyway
    /// (it is `noCopy`), so this is the data alone.
    pub ends_volatile: Option<crate::state::VolatileConditionKind>,
    /// Showdown `onSourceTryHeal` (Liquid Ooze): a heal taken off the holder
    /// (`BattleContext::drain_heal`).
    pub source_try_heal: Option<SourceTryHealHandler>,
    /// Showdown `onAllySetStatus` (Flower Veil, Sweet Veil): asked as a status is set on the
    /// holder or one of its active allies (Showdown's allies include the holder).
    pub ally_try_set_status: Option<TrySetStatusHandler>,
    /// Showdown `onAllyTryBoost` (Flower Veil): asked as a stat of the holder or one of its
    /// active allies changes, after the Pokémon's own item and ability.
    pub ally_try_stat_change: Option<TryStatChangeHandler>,
    /// Showdown `onTryAddVolatile` / `onAllyTryAddVolatile` with a condition or for allies
    /// (Leaf Guard, Sweet Veil, Flower Veil, Aroma Veil); see `VolatileGuard`.
    pub volatile_guard: Option<VolatileGuard>,
    /// Comatose: the holder counts as asleep where Showdown asks `hasAbility('comatose')`
    /// (Dream Eater, Hex, Infernal Parade, Wake-Up Slap, Nightmare:
    /// `engine::counts_as_asleep`). Its `onStart` only announces it.
    pub counts_as_asleep: bool,
    /// Unnerve, As One (`onFoeTryEatItem`): once the holder's `switch_in` has started it
    /// (`AbilityState::unnerved`, reset as it leaves: `onEnd`), no foe eats a berry.
    pub unnerve: bool,
    /// The kind of switch-in effect it starts, as the Gen 4 cartridge marks it announced
    /// (`StartNewAbility::Unannounced`); data, read in no other generation.
    pub announces: Option<crate::state::SwitchInAnnouncement>,
    /// Neutralizing Gas (DESIGN.md §41.2): while the holder is on the field every other ability
    /// is set aside (`engine::ignoring_ability`); its `onEnd` starts them again
    /// (`BattleContext::end_ability`).
    pub neutralizing_gas: bool,
    /// Pressure (`onDeductPP`): a move that meets the holder costs its user one more PP
    /// (`engine::pressure_holders`, DESIGN.md §15.15).
    pub pressure: bool,
    /// Gluttony: the holder eats a pinch berry at half HP (`HpShare::Pinch`). Showdown sets
    /// `abilityState.gluttony` as the ability starts and whenever the holder takes damage; the
    /// berries read the ability and that flag, which is always set for a holder on the field
    /// (the engine has no ability change without a start).
    pub gluttony: bool,
    /// Ripen (`onTryHeal`, `onTryEatItem`, `onEatItem`, `onSourceModifyDamage`): a berry's heal
    /// is doubled (Leftovers' and Berry Juice's only announce it), eating a berry announces it,
    /// and a hit a resist berry halved is halved again. Its `onChangeBoost` is the
    /// `modify_stat_change` handler `ripen::change_boost`.
    pub ripen: bool,
    /// Cheek Pouch (`onEatItem`): once a berry's own effect is over, the holder heals this share
    /// of its HP.
    pub eaten_berry_heal: Option<crate::rules::Fraction>,
    /// Cud Chew (`onEatItem`; its `onResidual` is its `residual`): a berry the holder eats it
    /// eats again at the second turn's end after (`AbilityState::cud_chew`).
    pub chews_the_cud: bool,
    /// Berserk, Anger Shell (`onDamage`, `onTryEatItem`, `onAfterMoveSecondary`): a move that
    /// strikes once and hurts the holder keeps its healing berries waiting for the move's end,
    /// where a drop from above half its HP to half or below changes these stats.
    pub half_hp_boosts: Option<HalfHpBoosts>,
    /// Protean, Libero (`onPrepareHit`): the holder takes its move's type before the move hits
    /// (Gen 9 once a stint, `AbilityRules`-free: `ConditionRules::protean_once_per_entry`).
    pub retypes_before_hit: bool,
    /// Gen 5+ Color Change (`onAfterMoveSecondary`): a damaging move that reached the holder
    /// gives it the move's type, once the move is over.
    pub retypes_after_move: bool,
    /// Flower Gift (`onAllyModifyAtk` priority 3, `onAllyModifySpD` priority 4): in the sun the
    /// holder's side — itself included — has ×1.5 Attack and Special Defense
    /// (`WeatherRules::flower_gift`, DESIGN.md §23.6). Its `onStart` / `onWeatherChange` switch
    /// Cherrim between its two formes, which have the same numbers
    /// (`BattleContext::flower_gift`, §43.2).
    pub flower_gift: bool,
    /// Desolate Land, Primordial Sea, Delta Stream (`onStart`, `onAnySetWeather`, `onEnd`): the
    /// strong weather the holder sets as it enters and ends as it leaves (DESIGN.md §23.5).
    pub strong_weather: Option<crate::state::WeatherKind>,
    /// Forecast (`onStart`, `onWeatherChange`): the holding species takes the forme of the
    /// weather it sees — only these formes' types differ (DESIGN.md §23.6, §43.2).
    pub forecast: Option<Forecast>,
    /// Mimicry (`onStart`, `onTerrainChange`): the holder takes the terrain's type, and its own
    /// types back when there is none (DESIGN.md §23.6).
    pub mimicry: bool,
    /// Shadow Tag, Arena Trap, Magnet Pull (`onFoeTrapPokemon`, `onFoeMaybeTrapPokemon`): an
    /// adjacent foe the filter takes cannot switch (`engine::trapped_by_ability`).
    pub traps_foes: Option<TrapFilter>,
    /// Gen 3 Magnet Pull (`onAnyTrapPokemon`, `onAnyMaybeTrapPokemon`): any adjacent Pokémon the
    /// filter takes, an ally too.
    pub traps_any: Option<TrapFilter>,
    /// Truant (`onBeforeMove`, priority 9; DESIGN.md §15.21): every other turn the holder loafs
    /// instead of moving, as the generation keeps count (`TruantRules`, BeforeMove's
    /// `BeforeMoveBlockReason::Truant`). Its `onStart` / Gen 3 `onSwitchIn` and Gen 3
    /// `onResidual` are the `switch_in` and `residual` handlers of `truant.rs`.
    pub truant: bool,
    /// Gen 6 Stance Change (`onBeforeMove`, priority 11): the holder's forme for the move it is
    /// about to use (`BattleContext::stance_change`, DESIGN.md §43.4).
    pub before_move_stance: Option<StanceChange>,
    /// Gen 7+ Stance Change (`onModifyMove`, priority 1): the same as the move starts — a called
    /// move too.
    pub move_stance: Option<StanceChange>,
    /// Zen Mode, Schooling, Shields Down, Hunger Switch, Power Construct (`onStart`,
    /// `onResidual` order 29): the forme the holder takes by itself (DESIGN.md §43.4).
    pub self_forme: Option<SelfForme>,
    /// Disguise, Ice Face (`onDamage` priority 1, `onCriticalHit`, `onEffectiveness`,
    /// `onUpdate`): the forme that takes one hit whole (DESIGN.md §43.4).
    pub absorbing: Option<AbsorbingForme>,
    /// Gulp Missile (`onSourceTryPrimaryHit`, `onDamagingHit`): the Cramorant that dives with
    /// Surf or Dive and spits its catch out when it is hit (DESIGN.md §43.4).
    pub gulp_missile: bool,
    /// Showdown `onSourceTryPrimaryHit`: the holder's move, as it is about to strike another
    /// Pokémon (Gulp Missile's Surf).
    pub source_try_primary_hit: Option<SourceTryPrimaryHitHandler>,
    /// Showdown `onWeatherChange` (Ice Face): the weather around the holder changed.
    pub weather_change: Option<SwitchHandler>,
    /// Battle Bond (`onSourceAfterFaint`): the Greninja that grows on a knock-out
    /// (DESIGN.md §43.4).
    pub battle_bond: bool,
    /// Zero to Hero (`onSwitchOut`, `onSwitchIn`): the Palafin that becomes its Hero forme as
    /// it leaves (DESIGN.md §43.4).
    pub zero_to_hero: bool,
    /// Commander (`onStart`, `onAnySwitchIn` priority −2, `onUpdate`): a Tatsugiri beside a
    /// Dondozo takes it into its mouth, which is the `commanding` / `commanded` volatiles
    /// (DESIGN.md §43.4).
    pub commander: bool,
}

/// What a forme of the holder refuses (DESIGN.md §43.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormeGuard {
    pub forme: crate::ids::SpeciesId,
    pub statuses: &'static [NonVolatileStatus],
    pub volatiles: &'static [crate::state::VolatileConditionKind],
}

impl FormeGuard {
    /// Whether the guard holds for `pokemon`: battling as its forme, not by a Transform (Showdown
    /// `target.species.id !== 'miniormeteor' || target.transformed`; Bulbapedia: a Pokémon that
    /// transformed into a Meteor Form Minior is not immune to status conditions, R-M11-93).
    pub fn holds(self, pokemon: &crate::state::PokemonState) -> bool {
        pokemon.transform.is_none() && crate::engine::species_of(pokemon) == Some(self.forme)
    }
}

/// Stance Change's formes (DESIGN.md §43.4): a holding species of its own, not transformed,
/// takes `attack` for a damaging move and `shield` for `shield_move`; another status move
/// changes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StanceChange {
    pub attack: crate::ids::SpeciesId,
    pub shield: crate::ids::SpeciesId,
    pub shield_move: crate::ids::MoveId,
}

/// Showdown `onImmunity` for a status or a volatile (`AbilityBehavior::status_immunity`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusImmunity {
    /// Magma Armor: `frz`.
    Status(NonVolatileStatus),
    /// Oblivious: `attract`.
    Volatile(crate::state::VolatileConditionKind),
}

/// What an ability's `onUpdate` cures on its holder (`AbilityBehavior::update`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbilityUpdate {
    /// Disguise, Ice Face: the forme that took a hit whole breaks into its other one
    /// (`forme_ability::AbsorbingForme::update`).
    BustedForme(AbsorbingForme),
    /// Commander: a Tatsugiri beside a Dondozo takes it into its mouth
    /// (`forme_ability::commander`).
    Commander,
    /// `-activate|p|ability: X` and `cureStatus()` while the holder has one of these.
    CureStatus(&'static [NonVolatileStatus]),
    /// Own Tempo (confusion), Oblivious (infatuation; Gen 6+ Taunt too:
    /// `ConditionRules::oblivious_covers_taunt`): these volatiles end.
    EndVolatiles(&'static [crate::state::VolatileConditionKind]),
}

/// Showdown `onTryAddVolatile` (the holder) or `onAllyTryAddVolatile` (the holder and its
/// active allies) returning `null`: these volatiles are never added while `when` holds for the
/// Pokémon they would go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VolatileGuard {
    pub kinds: &'static [crate::state::VolatileConditionKind],
    pub allies: bool,
    pub when: VolatileGuardWhen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolatileGuardWhen {
    Always,
    /// Leaf Guard: in sun.
    Sun,
    /// Flower Veil: the Pokémon is Grass-type.
    GrassType,
}

/// Whom a trapping ability keeps from switching (DESIGN.md §30.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrapFilter {
    /// Shadow Tag: anyone — from Gen 4 not another Shadow Tag
    /// (`SwitchingRules::shadow_tag_spares_its_like`).
    Anyone,
    /// Arena Trap: a grounded Pokémon (`engine::environment::grounded`).
    Grounded,
    /// Magnet Pull: a Steel type.
    SteelType,
}

/// Which of the holder's moves an ability retypes, and to what.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeChange {
    pub scope: TypeChangeScope,
    pub to: crate::dex::PokemonType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeChangeScope {
    /// Aerilate, Galvanize, Pixilate, Refrigerate: Normal-type moves, but not those that set
    /// their own type (Weather Ball, Revelation Dance …).
    NormalMoves,
    /// Liquid Voice: sound moves.
    SoundMoves,
    /// Normalize: every move but Struggle (Gen 7+: and those that set their own type).
    AllMoves,
}

/// An absorbing ability's side effect after refusing a move (`absorb_reaction`), and whether it
/// took: a heal, a boost, Flash Fire starting. One that did not says so (`-immune|p|[from]
/// ability: X`); one that did, only its own line. Showdown: part of `onTryHit`.
pub type AbsorbReactionHandler = for<'a> fn(&mut BattleContext<'a>, PokemonId) -> bool;

impl AbilityBehavior {
    /// Every Showdown callback some component of these behavior stands for.
    pub fn covered_callbacks(&self) -> Vec<&'static str> {
        effects::covered_callbacks(COMPONENTS, self)
    }

    /// These behavior without the components none of whose callbacks `declared` lists.
    pub fn restricted_to(self, declared: &[String]) -> Self {
        effects::restricted_to(COMPONENTS, self, declared)
    }
}
