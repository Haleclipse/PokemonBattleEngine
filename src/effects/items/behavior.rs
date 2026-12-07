//! `ItemBehavior`: an item's typed behavior, the handlers it holds and the values its fields take
//! (DESIGN.md §25.1).

use super::components::COMPONENTS;
use crate::dex::{MoveCategory, PokemonType};
use crate::effects;
use crate::effects::abilities::AccuracyBoost;
use crate::effects::{ResidualParticipant, SwitchHandler};
use crate::engine::{
    AfterHitHandler, BattleContext, DamageResolutionHandler, DamagingHitReactionHandler,
    EffectSource, OffensiveStatContext, OrderedHandler, TryHitContext, TryHitResult,
    TrySetStatusContext, TrySetStatusResult, TryStatChangeHandler,
};
use crate::ids::{MoveId, PokemonId, SpeciesId};
use crate::rules::{BerryHeal, BerryRules, Fraction, HpShare};
use crate::state::{NonVolatileStatus, Stat};

/// The holder's move is decided and about to run (a Choice item locks onto it).
/// Showdown: `onModifyMove` (Gen 4: `onAfterMove`).
pub type MoveDecidedHandler = for<'a> fn(&mut BattleContext<'a>, PokemonId, MoveId);
pub type TryHitHandler = for<'a> fn(&mut TryHitContext<'a>) -> TryHitResult;
pub type TrySetStatusHandler = for<'a> fn(&TrySetStatusContext<'a>) -> TrySetStatusResult;
pub type AfterSetStatusHandler =
    for<'a> fn(&mut BattleContext<'a>, PokemonId, NonVolatileStatus, EffectSource);
/// Showdown `onModifyAtk` / `onModifySpA`: the 4096-based `chainModify` the handler adds.
pub type ModifyOffenseHandler = for<'a> fn(&mut OffensiveStatContext<'a>) -> Option<u32>;

/// Showdown `onBasePower` as data: a fixed 4096-based multiplier for the moves the filter
/// admits (type-boosting items 4915 = ×1.2 at priority 15, Muscle Band / Wise Glasses 4505 =
/// ×1.1 at priority 16). Applied once, after the base-power handlers, with Showdown's
/// round-half-down `modify`.
#[derive(Clone, Copy)]
pub struct BasePowerBoost {
    pub filter: BoostFilter,
    pub numerator: u32,
    /// Showdown `onBasePowerPriority` (type boosters 15, Muscle Band / Wise Glasses 16).
    pub priority: i16,
    /// A type-boosting item's multiplier where the generation boosts the attacking stat
    /// instead (`TypeItemStage::OffensiveStat`: the `onModifyAtk` / `onModifySpA` of Gen 3's
    /// items, ×1.1 = 4505; Sea Incense ×1.05 = 4300).
    pub stat_numerator: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BoostFilter {
    MoveType(PokemonType),
    Category(MoveCategory),
    /// Every move of a holder of these species (Gen 4 Light Ball: Pikachu).
    Species(&'static [SpeciesId]),
    /// A punching move (Punching Glove).
    Punch,
    /// A move of one of these types by a holder of these species (Soul Dew from Gen 7:
    /// Latias / Latios, Psychic and Dragon).
    SpeciesAndMoveTypes(&'static [SpeciesId], &'static [PokemonType]),
    /// Every move of a holder whose own species is exactly one of these, formes included
    /// (Ogerpon's masks: `baseSpecies.name.startsWith('Ogerpon-Cornerstone')` covers the
    /// forme and its Terastal one).
    OwnFormes(&'static [SpeciesId]),
}

impl BoostFilter {
    /// Whether the boost applies to `move_def` used by a holder of `species`. Showdown checks
    /// the species (Gen 3-4) or the base species (Gen 5+); the forme index is ignored, so a
    /// Pikachu in a cap and an Alolan Marowak count, and no other forme exists where the
    /// species is checked.
    pub fn admits(&self, species: Option<SpeciesId>, move_def: &crate::dex::ResolvedMove) -> bool {
        match *self {
            Self::MoveType(move_type) => move_def.move_type == move_type,
            Self::Category(category) => move_def.category == category,
            Self::Species(list) => is_one_of(species, list),
            Self::Punch => move_def.flags.punch,
            Self::SpeciesAndMoveTypes(list, types) => {
                is_one_of(species, list) && types.contains(&move_def.move_type)
            }
            Self::OwnFormes(list) => species.is_some_and(|species| list.contains(&species)),
        }
    }
}

fn is_one_of(species: Option<SpeciesId>, list: &[SpeciesId]) -> bool {
    species.is_some_and(|species| list.iter().any(|entry| entry.same_species(species)))
}

/// Showdown `onModifyAtk` / `onModifySpA` / `onModifyDef` / `onModifySpD` as data, one per
/// stat: a species' own item doubling that stat of its holder (Light Ball, Thick Club, Deep
/// Sea Tooth …) or any holder's (Assault Vest), chained into the stat's `Modify*` event at its
/// priority.
#[derive(Clone, Copy)]
pub struct StatBoost {
    /// The species the item is for (formes included, as in `BoostFilter::admits`); empty: every
    /// holder.
    pub species: &'static [SpeciesId],
    /// 4096-based.
    pub numerator: u32,
    /// Showdown `onModify*Priority`.
    pub priority: i16,
    /// Which species of the holder the item asks.
    pub check: SpeciesCheck,
}

/// Which species of its holder a species' own item asks (DESIGN.md §41.7).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SpeciesCheck {
    /// The generation's (`StatRules::species_items_read_battling`).
    ByGeneration,
    /// The species it battles as, untransformed (`species.name === 'Ditto' && !transformed`):
    /// Metal Powder, Quick Powder — but Gen 3's Metal Powder asks the species alone
    /// (`StatRules::metal_powder_ignores_transform`).
    Untransformed,
}

impl StatBoost {
    /// The 4096-based modifier for `holder`, when it is one the item is for.
    pub fn modifier_for(
        &self,
        rules: &crate::rules::ResolvedRules,
        holder: &crate::state::PokemonState,
    ) -> Option<u32> {
        let species = match self.check {
            SpeciesCheck::ByGeneration => crate::engine::item_species(rules, holder),
            SpeciesCheck::Untransformed => (holder.transform.is_none()
                || rules.stats.metal_powder_ignores_transform)
                .then(|| crate::engine::species_of(holder))
                .flatten(),
        };
        (self.species.is_empty() || is_one_of(species, self.species)).then_some(self.numerator)
    }
}

/// A species' own critical-hit item (`ItemBehavior::species_crit_boost`).
#[derive(Clone, Copy)]
pub struct SpeciesCritBoost {
    pub species: &'static [SpeciesId],
    pub stages: u8,
}

impl SpeciesCritBoost {
    /// The stages for a holder of `species`, when it is one the item is for.
    pub fn stages_for(&self, species: Option<SpeciesId>) -> Option<u8> {
        is_one_of(species, self.species).then_some(self.stages)
    }
}

/// Both defenses' 4096-based modifier at a priority (`ItemBehavior::unevolved_defenses`).
#[derive(Clone, Copy)]
pub struct DefensesBoost {
    pub numerator: u32,
    /// Showdown `onModifyDefPriority` / `onModifySpDPriority`.
    pub priority: i16,
}

/// An item's `onModifyMove` on its holder's moves, as data.
#[derive(Clone, Copy, Default)]
pub struct ItemMoveEdit {
    /// A punching move loses `contact` (Punching Glove, `onModifyMovePriority` 1).
    pub punch_no_contact: bool,
    /// King's Rock, Razor Fang: the holder's damaging move gains a flinch chance of its own
    /// (a secondary marked `from_item`), for the moves `ItemFlinchRules` names — after Sheer
    /// Force has taken the move's own secondaries (Showdown: the item's `onModifyMove` at
    /// priority −1 runs after the ability's at 0; issues.md I13).
    pub adds_flinch: bool,
    /// Loaded Dice: no accuracy check after the first hit (`multiaccuracy` deleted); a 2-5
    /// hit move strikes 4 or 5 times, a 10-hit one 4 to 10 (Showdown `hitStepMoveHitLoop`:
    /// a 2 or 3 drawn becomes `5 - random(2)`, 10 becomes `10 - random(7)` — uniform either way).
    pub loaded_dice: bool,
}

/// Showdown `onModifyDamage` as data: a 4096-based multiplier chained into the ModifyDamage
/// step (Life Orb 5324 = ×1.3; Expert Belt 4915 = ×1.2 on a super-effective hit).
#[derive(Clone, Copy)]
pub struct FinalDamageBoost {
    pub numerator: u32,
    pub only_super_effective: bool,
}

/// Showdown `onAfterBoost` of the holder's item, after its ability's: the request, and what came
/// of it — whether or not the stage moved (Adrenaline Orb).
pub type ItemAfterBoostHandler = for<'a> fn(
    &mut BattleContext<'a>,
    PokemonId,
    crate::engine::StatChangeRequest,
    crate::engine::StatChangeResult,
);

/// Showdown `onAfterMoveSecondarySelf` on the user's item: once after a damaging move that
/// landed (Life Orb's recoil).
pub type AfterMoveSelfHandler =
    for<'a> fn(&mut BattleContext<'a>, PokemonId, &crate::dex::ResolvedMove);

#[derive(Clone, Copy, Default)]
pub struct ItemBehavior {
    pub base_power_boost: Option<BasePowerBoost>,
    pub final_damage_boost: Option<FinalDamageBoost>,
    pub after_move_self: Option<AfterMoveSelfHandler>,
    /// Showdown `onModifySpe` (Choice Scarf ×1.5; the Power items, Macho Brace, Iron Ball
    /// ×0.5).
    pub modify_speed: Option<Fraction>,
    /// Gen 4's `onModifyDamagePhase2` (Life Orb ×1.3, floored), used where the generation's
    /// damage order has a `ModifyDamagePhase2` step instead of the 4096-based
    /// `final_damage_boost`; the matching `after_move_self` then needs a hit on a body (the
    /// Gen 4 volatile is only set when the target had no Substitute).
    pub damage_phase2: Option<Fraction>,
    /// Safety Goggles (Showdown `onImmunity` sandstorm / hail / powder + `onTryHit`): no
    /// weather chip, powder moves refused.
    pub weather_and_powder_immune: bool,
    /// Utility Umbrella (`Pokemon.effectiveWeather` in the simulator; its `onStart` / `onUpdate`
    /// / `onEnd` only tell `WeatherChange` listeners — Forecast, Flower Gift — which are not
    /// modelled): no sun or rain for its holder (`engine::weather_for`).
    pub umbrella: bool,
    /// Showdown `ignoreKlutz`: Klutz leaves the item's effects alone (the snapshot's data, set
    /// as the registry resolves it).
    pub ignores_klutz: bool,
    /// `onSetAbility` (Ability Shield's `-block`, Gen 4 Griseous Orb's `false`): the holder's
    /// ability is not changed (Skill Swap, Role Play …: `BattleContext::set_ability`).
    pub refuses_ability_change: bool,
    /// Showdown `onPlate` (the snapshot's `plate`): the type this Plate (or type Z-Crystal)
    /// gives its holder's Multitype and its Judgment (DESIGN.md §43.4).
    pub plate: Option<crate::dex::PokemonType>,
    /// Showdown `onMemory` (the snapshot's `memory`): the type this Memory gives its holder's
    /// RKS System (Silvally) and its Multi-Attack (DESIGN.md §43.4).
    pub memory: Option<crate::dex::PokemonType>,
    /// Showdown `onDrive` (the snapshot's `drive`): the type this Drive gives Techno Blast
    /// (DESIGN.md §43.4).
    pub drive: Option<crate::dex::PokemonType>,
    /// Protective Pads (`checkMoveMakesContact`, DESIGN.md §43.4): the holder's contact moves
    /// count as no contact — for every reaction against it that asks
    /// (`engine::move_makes_contact`), but not for the items and abilities that read the move's
    /// `contact` flag itself (Tough Claws, Fluffy, Unseen Fist, Punching Glove's own edit), nor
    /// for Poison Touch: the Pads take no contact away, they only spare their holder what
    /// contact does to it (issues.md I8, R-M8-104).
    pub pads_no_contact: bool,
    /// Showdown `isChoice`: the item a `choicelock` needs its holder to keep holding (the
    /// snapshot's data, set as the registry resolves it).
    pub is_choice: bool,
    /// The Choice items' `onModifyAtk` / `onModifySpA` / `onModifySpe`: `if
    /// (pokemon.volatiles['dynamax']) return;` — their stat boost does not apply while the
    /// holder is Dynamaxed (DESIGN.md §44.5).
    pub boosts_suspended_by_dynamax: bool,
    /// Showdown `isBerry` / `isGem` (the snapshot's data, set as the registry resolves it):
    /// what Incinerate burns.
    pub is_berry: bool,
    pub is_gem: bool,
    /// Showdown `fling.basePower` (the snapshot's `fling_bp`, set as the registry resolves it):
    /// Fling's power with the item; `None` when Fling cannot throw it.
    pub fling_power: Option<u16>,
    /// Showdown `fling.status` / `fling.volatileStatus`: what Fling does with the item beyond
    /// its damage (the engine's own data, DESIGN.md R227). A berry is eaten by the target
    /// instead (`ItemBehavior::eat_effect`).
    pub fling_effect: Option<FlingEffect>,
    /// Showdown `naturalGift` (the snapshot's, set as the registry resolves it): Natural Gift's
    /// type and power with the berry.
    pub natural_gift: Option<NaturalGift>,
    /// Showdown `onTakeItem` refusing to let the item go (`engine::item_refuses_take`).
    pub take_refusal: Option<TakeRefusal>,
    /// Gen 4's Griseous Orb (`onTakeItem: false`): it is never taken, whoever holds it.
    pub refuses_take_always: bool,
    /// A Primal Orb (Showdown `isPrimalOrb`): its `formeChange` prints `-primal` instead of
    /// `-mega`, and its holder's reversion is permanent.
    pub primal_orb: bool,
    /// Sticky Barb (`onHit`): a contact move's user holding nothing takes it
    /// (`BattleContext::sticky_barb_transfer`; Gen 4 after the contact abilities,
    /// `ItemTransferRules::sticky_barb_after_contact_abilities`).
    pub sticks_to_contact: bool,
    pub try_hit: Option<TryHitHandler>,
    pub try_set_status: Option<TrySetStatusHandler>,
    pub after_set_status: Option<AfterSetStatusHandler>,
    pub modify_offense: Option<OrderedHandler<ModifyOffenseHandler>>,
    /// Reaction to a hit that reached the holder's HP (`onDamagingHitOrder` 2).
    /// Showdown: `onDamagingHit`.
    pub damaging_hit_reaction: Option<OrderedHandler<DamagingHitReactionHandler>>,
    /// Air Balloon: a move's hit on the holder's Substitute pops it as well (`onAfterSubDamage`;
    /// its `onStart` only announces the item).
    pub pops_on_substitute_hit: bool,
    /// The Resolve stage of a DamageRequest, execution order lowest first (Focus Sash, Focus
    /// Band 40).
    /// Showdown: `onDamage`.
    pub damage_resolution: Option<OrderedHandler<DamageResolutionHandler>>,
    /// An item that, armed for a move, holds every hit of it that would knock its holder out
    /// (`MovePipeline`; the holder is left at 1).
    pub holds_for_the_move: Option<HoldsForTheMove>,
    /// Custap Berry: at a quarter of its HP (half with Gluttony) the holder's move goes first in
    /// its bracket and the berry is eaten (`ActionOrderRules::custap_eaten_as_the_move_begins`).
    pub pinch_priority: bool,
    /// Absorb Bulb, Cell Battery, Luminous Moss, Snowball, Weakness Policy (`onDamagingHit` →
    /// `useItem`, the item's `boosts`): a hit that qualifies uses the item up for these stat
    /// changes (`damaging_hit_reaction`: `hit_items::use_on_hit`).
    pub used_on_hit: Option<UsedOnHit>,
    /// Electric / Grassy / Misty / Psychic Seed, Room Service (`onStart`, `onTerrainChange` /
    /// `onAnyPseudoWeatherChange` → `useItem`, the item's `boosts`): used up while the field has
    /// this (`field_items`).
    pub used_on_field: Option<UsedOnField>,
    /// Showdown `onSwitchInPriority` for the item's `switch_in` (the seeds, Room Service: −1).
    pub switch_in_priority: i8,
    /// Shed Shell (`onTrapPokemon` / `onMaybeTrapPokemon`, priority −10: after every trap): the
    /// holder can always switch out — only a move it is locked into or a recharge holds it.
    pub frees_from_traps: bool,
    /// Jaboca Berry (physical), Rowap Berry (special) (`onDamagingHit`): a hit of this category
    /// makes the holder eat it — standing or not (Showdown `eatItem` lets these two go at 0 HP) —
    /// and costs the attacker an eighth of its max HP, a quarter with the holder's Ripen
    /// (`damaging_hit_reaction`: `hit_items::recoil_on_hit`;
    /// `BerryRules::recoil_berries_need_the_attacker`).
    pub recoil_berry: Option<crate::dex::MoveCategory>,
    /// Enigma Berry (`onTryEatItem`; its `onHit` is `on_hit`): a super effective hit makes the
    /// holder eat it and restore this share of its max HP — refused with the heal (`TryHeal`:
    /// Heal Block) (`hit_items::heal_on_super_effective_hit`).
    pub super_effective_heal: Option<crate::rules::Fraction>,
    /// Showdown `onHit` of the holder's item (`runEvent('Hit')`, after its ability's: a damaging
    /// hit on the holder's HP, before the secondaries and `DamagingHit`): Enigma Berry.
    pub on_hit: Option<DamagingHitReactionHandler>,
    /// Throat Spray (`onAfterMoveSecondarySelf`): a sound move of the holder's that did something
    /// — a status one too, unless Sheer Force kept the event from running — makes it use the
    /// item up for these stat changes (`after_move`: `hit_items::use_after_a_sound_move`).
    pub used_after_a_sound_move: Option<&'static [(Stat, i8)]>,
    /// Showdown `onAfterBoost` (Adrenaline Orb: `hit_items::adrenaline_orb`; Eject Pack).
    pub after_boost: Option<ItemAfterBoostHandler>,
    /// Showdown `onFoeAfterBoost`: a foe of the holder's had a stat change (Mirror Herb).
    pub foe_after_boost: Option<ItemAfterBoostHandler>,
    /// Mirror Herb (`onUse`, `onEnd`): its use gives the holder the raises it kept
    /// (`stage_items::use_kept_raises`; `ItemState::kept_raises`).
    pub copies_foe_raises: bool,
    /// Eject Pack (`onUseItem`, `onUse`, `onEnd`): its use orders the holder out after a drop
    /// (`eject_pack::eject`; `ItemState::eject`).
    pub ejects_after_a_drop: bool,
    /// Showdown `onAnySwitchIn` (priority, handler): after a Pokémon's switch-in handlers, by
    /// their priority (White Herb −2) — `BattleEngine::run_any_switch_in`.
    pub any_switch_in: Option<(i8, crate::effects::SwitchHandler)>,
    /// Showdown `onAnyAfterMove`: after any Pokémon's move (`MovePipeline::any_after_move`).
    pub any_after_move: Option<crate::effects::SwitchHandler>,
    /// Showdown `onAnyAfterTerastallization` (Mirror Herb): after any Pokémon Terastallized
    /// (`BattleEngine::run_after_terastallization`, DESIGN.md §44.6).
    pub any_after_terastallization: Option<crate::effects::SwitchHandler>,
    /// Showdown `onAnyAfterMega` (DESIGN.md §44.3): White Herb, Eject Pack and Mirror Herb run
    /// the same handler as their `onAnyAfterMove`.
    pub any_after_mega: Option<crate::effects::SwitchHandler>,
    /// White Herb (`onUse`): its use sets the holder's lowered stats back to 0
    /// (`stage_items::restore_lowered_stats`).
    pub restores_lowered_stats: bool,
    /// Shell Bell (`onAfterMoveSecondarySelf`, priority −1): the holder heals this share of the
    /// damage its move dealt (`ConditionRules::shell_bell`; `MovePipeline::shell_bell`).
    pub heals_off_damage_dealt: Option<crate::rules::Fraction>,
    /// Big Root (`onTryHeal`, priority 1: ahead of Heal Block and Liquid Ooze): a drain, Leech
    /// Seed, Ingrain, Aqua Ring or Strength Sap heals the holder more
    /// (`BattleContext::big_root`, `ConditionRules::big_root_truncates`).
    pub boosts_absorbed_heals: bool,
    /// Destiny Knot (`onAttract`, priority −100): the holder's infatuation infatuates whoever
    /// caused it (`BattleContext::set_attract`).
    pub reciprocates_infatuation: bool,
    /// Kee Berry, Maranga Berry (`onAfterMoveSecondary` → `eatItem`): a move of this category
    /// that hit the holder makes it eat the berry (`after_hit`: `hit_items::eat_after_a_hit`).
    pub eaten_after_a_hit: Option<crate::dex::MoveCategory>,
    /// TryBoost stage of a stat change (Clear Amulet …).
    pub try_stat_change: Option<TryStatChangeHandler>,
    /// Leftovers, Black Sludge, the status orbs: take part in the residual schedule.
    /// Showdown: `onResidual`.
    pub residual: Option<ResidualParticipant>,
    /// Reaction to a damaging move that hit the holder, once per move (Showdown
    /// `onAfterMoveSecondary`); lowest priority first (Eject Button 0, Red Card 1).
    pub after_hit: Option<OrderedHandler<AfterHitHandler>>,
    /// The holder's move is decided (a Choice item locks onto it).
    /// Showdown: `onModifyMove` (Gen 4: `onAfterMove`).
    pub move_decided: Option<MoveDecidedHandler>,
    /// The holder entered the field (a Choice item forgets its lock).
    /// Showdown: `onStart`.
    pub switch_in: Option<SwitchHandler>,
    /// The volatile the item's own `condition` is (Showdown `item.condition`, Metronome's
    /// `metronome`): a Pokémon holding that one that no longer holds the item loses it when
    /// its handlers next check (`!pokemon.hasItem(...)`).
    pub condition: Option<crate::state::VolatileConditionKind>,
    /// Showdown `onModifyCritRatio` (Scope Lens, Razor Claw +1).
    pub crit_ratio_boost: u8,
    /// Showdown `onModifyCritRatio` for a species (Leek, Stick, Lucky Punch): +2 stages — Gen 2
    /// sets the stage instead (`DamageRules::species_crit_item_sets_stage`).
    pub species_crit_boost: Option<SpeciesCritBoost>,
    /// Showdown `onFractionalPriority` (Quick Claw, Lagging Tail, Full Incense).
    pub fractional_priority: Option<crate::effects::FractionalPriority>,
    /// Showdown `onModifyAtk` as data (Light Ball, Thick Club).
    pub attack_boost: Option<StatBoost>,
    /// Showdown `onModifySpA` as data (Light Ball, Deep Sea Tooth, Gen 3-6 Soul Dew).
    pub special_attack_boost: Option<StatBoost>,
    /// Showdown `onModifyDef` as data (Metal Powder).
    pub defense_boost: Option<StatBoost>,
    /// Showdown `onModifySpD` as data (Deep Sea Scale, Gen 3-6 Soul Dew).
    pub special_defense_boost: Option<StatBoost>,
    /// Showdown `onModifySpe` for a species (Quick Powder: Ditto ×2).
    pub speed_boost: Option<StatBoost>,
    /// Showdown `onModifyWeight`: the holder's weight times this, truncated (Float Stone ×1/2).
    pub weight_modifier: Option<Fraction>,
    /// Iron Ball's `onEffectiveness` (Gen 5+): a Ground move is neutral on a Flying-type holder
    /// — against each of its types, so a Skarmory's Steel weakness goes too — unless Ingrain
    /// holds it down (Smack Down and Gravity are not modelled). The grounding itself is
    /// Showdown's `isGrounded` naming the item, in every generation
    /// (`engine::environment::grounded`): Gen 4 applies the rest of the chart.
    pub flying_holder_takes_ground_neutrally: bool,
    /// Showdown `onSourceModifyAccuracy`: the accuracy of the holder's moves (Wide Lens, Zoom
    /// Lens).
    pub accuracy_boost: Option<AccuracyBoost>,
    /// Showdown `onModifyAccuracy`: the accuracy of moves aimed at the holder (Bright Powder,
    /// Lax Incense).
    pub evasion_boost: Option<AccuracyBoost>,
    /// Eviolite (`onModifyDef` + `onModifySpD`): both defenses of a holder that is not fully
    /// evolved (`ResolvedSpecies::nfe`: Showdown `baseSpecies.nfe`, the species the holder
    /// entered the battle as).
    pub unevolved_defenses: Option<DefensesBoost>,
    /// Assault Vest (`onDisableMove`): the holder cannot choose a status move.
    pub disables_status_moves: bool,
    /// Showdown `onModifyMove` on the holder's own moves (Punching Glove, Loaded Dice):
    /// `engine::modified_move`, after the ability's.
    pub move_edit: Option<ItemMoveEdit>,
    /// Power Herb (`onChargeMove`): a charging move of the holder's attacks on its first turn,
    /// the herb used up (`engine::two_turn::charge_skip`).
    pub skips_charge: bool,
    /// Ring Target (`onNegateImmunity: false`): moves the holder's types are immune to hit it,
    /// neutrally; a Ground move still misses a Levitate holder (Showdown `isGrounded` with
    /// `negateImmunity` skips only the Flying check).
    pub negates_type_immunity: bool,
    /// Showdown `onModifySecondaries` (Covert Cloak): as Shield Dust.
    pub shields_secondaries: bool,
    /// Showdown `onSourceModifyDamage` of a resist berry: a hit of its type (super effective
    /// unless it is Chilan Berry's Normal) on the holder's body — not its Substitute — makes the
    /// holder eat it (`BattleContext::eat_item`), and the damage is halved.
    pub weakening_berry: Option<WeakeningBerry>,
    /// Showdown `onEat`: what eating the berry does (`BattleContext::eat_item`).
    pub eat_effect: Option<EatEffect>,
    /// Showdown `onUpdate`: what the item does at an `Update` (DESIGN.md §40).
    pub update: Option<ItemUpdate>,
    /// What the item does at the top of every turn, before the choices: Gen 2's Berserk Gene
    /// (pokecrystal `BattleTurn` → `HandleBerserkGene`; Showdown's `onUpdate`, issues.md I220).
    pub turn_start: Option<SwitchHandler>,
    /// A gem (`onSourceTryPrimaryHit`): the holder's damaging move of this type, as it is about
    /// to strike a target other than the holder, uses the gem up, and that move — every hit, every
    /// target, and nothing after it — gets `DamageRules::gem_boost` (issues.md I10: Showdown's
    /// `gem` volatile outlives the move).
    pub gem: Option<PokemonType>,
}

/// What a flung item does to the target besides the damage (`ItemBehavior::fling_effect`):
/// a secondary without a chance that Fling's `onPrepareHit` adds to the move, or the item's
/// `fling.effect`, which becomes the move's `onHit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlingEffect {
    /// Flame Orb, Toxic Orb, Light Ball, Poison Barb (`fling.status`).
    Status(NonVolatileStatus),
    /// King's Rock, Razor Fang (`fling.volatileStatus: 'flinch'`).
    Flinch,
    /// White Herb (`fling.effect`): the target's lowered stages back to 0 (DESIGN.md R-M8-86).
    ClearLoweredStages,
    /// Mental Herb (`fling.effect`): the target is cured as the herb's holder would be
    /// (`BattleContext::cure_mental_herb_volatiles`, DESIGN.md R-M8-86).
    CureMentalHerbVolatiles,
}

/// A berry's Natural Gift (`ItemBehavior::natural_gift`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NaturalGift {
    pub move_type: PokemonType,
    pub power: u16,
}

/// A resist berry (`ItemBehavior::weakening_berry`).
#[derive(Clone, Copy)]
pub struct WeakeningBerry {
    pub move_type: PokemonType,
    /// Only a super-effective hit (every resist berry but Chilan Berry).
    pub super_effective_only: bool,
}

/// What a hit has to be for the holder to use its item up (`ItemBehavior::used_on_hit`), and the
/// stat changes the item's `boosts` then make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsedOnHit {
    pub when: UsedOnHitWhen,
    pub boosts: &'static [(Stat, i8)],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsedOnHitWhen {
    /// A move of this type (Absorb Bulb, Cell Battery, Luminous Moss, Snowball).
    MoveType(crate::dex::PokemonType),
    /// A super-effective hit that is not a fixed damage (Weakness Policy).
    SuperEffective,
}

/// What the field has to have for the holder to use its item up (`ItemBehavior::used_on_field`),
/// and the stat changes the item's `boosts` then make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsedOnField {
    pub when: FieldItemWhen,
    pub boosts: &'static [(Stat, i8)],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldItemWhen {
    /// This terrain (the seeds).
    Terrain(crate::state::TerrainKind),
    /// Trick Room (Room Service).
    TrickRoom,
}

/// How an item holds a move's hits (`ItemBehavior::holds_for_the_move`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldsForTheMove {
    /// Gen 4 Focus Sash (`onTryHit`: a `focussash` condition for the move, its `onDamage` and
    /// `onAfterMoveSecondary`; pokeplatinum's `focusItemActivated` lasts the move too): armed as
    /// the move reaches the holder at full HP; the sash goes after the move if it held a hit.
    /// The Gen 4 confusion self-hit checks it as well (issues.md I39).
    FromFullHp,
    /// Focus Band where `ConditionRules::focus_band_lasts_the_move` (Gen 3-4, issues.md I38):
    /// armed by a successful roll on any hit of the move; the band stays held.
    OnChance,
}

/// A berry's `onEat` (`ItemBehavior::eat_effect`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EatEffect {
    /// Nothing of its own (a resist berry: its effect is the halving that made the holder eat
    /// it, Showdown's empty `onEat`).
    Nothing,
    /// No effect in a battle, and Showdown's `onEat: false` (Razz Berry, the berries that lower
    /// a base stat's effort …, DESIGN.md R221): eaten from its holder's hand as any berry is,
    /// but a Pokémon eating it from another's (Bug Bite, Pluck) runs no `EatItem` and has not
    /// eaten a berry (`ateBerry`).
    Inert,
    /// Cures the eater's status when it is one of these (`if (pokemon.status === …)
    /// pokemon.cureStatus()`): the berry's own trigger always holds when its holder eats it at
    /// an `Update`; one eaten otherwise (Bug Bite, Stuff Cheeks) may find nothing to cure.
    CureStatus(&'static [crate::state::NonVolatileStatus]),
    /// Ends the holder's confusion (`removeVolatile('confusion')`).
    CureConfusion,
    /// Cures any status, then ends confusion (Lum Berry, Miracle Berry).
    CureStatusAndConfusion,
    /// Restores HP (Oran Berry, Gen 2's Berry and Gold Berry). Its `onTryEatItem` refuses the
    /// berry while the heal would be (`TryHeal`: Heal Block).
    Heal(BerryHeal),
    /// Sitrus Berry: restores the generation's `BerryRules::sitrus_heal`, refused as `Heal` is.
    SitrusHeal,
    /// A confusion berry (Figy, Wiki, Mago, Aguav, Iapapa): restores the generation's share
    /// (`BerryRules::confusion_berry_heal`), then confuses a holder whose nature lowers this
    /// stat. Its `onTryEatItem` refuses it as `Heal`'s does.
    ConfusionBerryHeal(crate::state::Stat),
    /// Raises the stat one stage (`this.boost(...)`: Liechi, Ganlon, Salac, Petaya, Apicot
    /// Berry).
    Boost(crate::state::Stat),
    /// Lansat Berry: Focus Energy (`addVolatile('focusenergy')`).
    FocusEnergy,
    /// Starf Berry: one of the five stats below +6, drawn (`this.sample(...)`), rises two
    /// stages; nothing when all five are at +6.
    RandomBoost,
    /// Micle Berry: the holder's next move that checks accuracy is more accurate
    /// (`addVolatile('micleberry')`, `BerryRules::micle`).
    NextMoveAccuracy,
    /// Leppa Berry (10), Mystery Berry (5): this much PP back to the first move with none left —
    /// a forced eat (Cud Chew) finding none: to the first below its max — Ripen doubling it, up
    /// to the move's max.
    RestorePp(u8),
}

impl EatEffect {
    /// Whether the effect has room on `pokemon` (`BerryRules::stat_berries_need_room`): a
    /// stat below +6, no Focus Energy yet, one of Starf Berry's five stats below +6. Every other
    /// effect always has.
    pub fn has_room(self, pokemon: &crate::state::PokemonState) -> bool {
        match self {
            Self::Boost(stat) => pokemon.stages.get(stat) < 6,
            Self::FocusEnergy => !pokemon
                .volatiles
                .contains(crate::state::VolatileConditionKind::FocusEnergy),
            Self::RandomBoost => crate::engine::STAGED_STATS
                .iter()
                .take(5)
                .any(|stat| pokemon.stages.get(*stat) < 6),
            _ => true,
        }
    }
}

/// An item's `onUpdate` (`ItemBehavior::update`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemUpdate {
    /// The holder eats it while the trigger holds (`eatItem()`).
    Eat(EatTrigger),
    /// Berry Juice (`onUpdate`): at this share of HP, unless the heal would be refused
    /// (`TryHeal`), the holder uses it up (`useItem()`: not eaten, so no Unnerve) and heals.
    UseToHeal { at: HpShare, amount: BerryHeal },
    /// Mental Herb (`onUpdate`): while the holder has one of the conditions it cures, it uses
    /// the herb up (`useItem()`) and is rid of all of them
    /// (`BattleContext::use_mental_herb`, `ConditionRules::mental_herb_cures_only_infatuation`).
    CureVolatiles,
    /// Booster Energy (`onUpdate`, once its `onStart` ran): `BattleContext::use_booster_energy`.
    BoosterEnergy,
}

/// When an `Update` makes the holder eat its berry (`ItemUpdate::Eat`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EatTrigger {
    /// The holder has one of these statuses.
    Status(&'static [NonVolatileStatus]),
    /// The holder is confused.
    Confused,
    /// The holder has a status or is confused.
    StatusOrConfused,
    /// The holder's HP is down to this share.
    HpAtMost(HpShare),
    /// The holder's HP is down to the generation's confusion-berry share
    /// (`BerryRules::confusion_berry_at`).
    ConfusionBerryHp,
    /// A move of the holder's has no PP left (Leppa Berry, Mystery Berry: `moveSlots.some(move
    /// => move.pp === 0)`).
    MoveOutOfPp,
}

impl EatTrigger {
    /// Whether it waits for a status or confusion (the status berries: `BerryRules::status_berries`
    /// says where those are eaten).
    pub const fn cures(self) -> bool {
        matches!(
            self,
            Self::Status(_) | Self::Confused | Self::StatusOrConfused
        )
    }

    /// Whether the generation leaves the berry to the end of the turn instead of an `Update`,
    /// though its item has no `onResidual` of its own: Gen 2's status berries
    /// (`StatusBerryTiming::InflictionOrTurnEnd`, issues.md I33), Gen 2-3's PP berries
    /// (`BerryRules::pp_berries_at_turn_end`, I49).
    pub fn at_turn_end(self, berries: &BerryRules) -> bool {
        (self.cures()
            && berries.status_berries == crate::rules::StatusBerryTiming::InflictionOrTurnEnd)
            || (matches!(self, Self::MoveOutOfPp) && berries.pp_berries_at_turn_end)
    }

    /// Whether it holds for `pokemon`; `gluttony`: its ability is Gluttony.
    pub fn holds(
        self,
        pokemon: &crate::state::PokemonState,
        berries: &BerryRules,
        gluttony: bool,
    ) -> bool {
        let confused = || {
            pokemon
                .volatiles
                .contains(crate::state::VolatileConditionKind::Confusion)
        };
        match self {
            Self::Status(statuses) => pokemon
                .status
                .is_some_and(|status| statuses.contains(&status.kind)),
            Self::Confused => confused(),
            Self::StatusOrConfused => pokemon.status.is_some() || confused(),
            Self::HpAtMost(share) => berries.reached(share, pokemon.hp, pokemon.max_hp, gluttony),
            Self::ConfusionBerryHp => berries.reached(
                berries.confusion_berry_at,
                pokemon.hp,
                pokemon.max_hp,
                gluttony,
            ),
            Self::MoveOutOfPp if berries.pp_berry_reads_own_slots => {
                pokemon.base_slots().any(|slot| slot.pp == 0)
            }
            Self::MoveOutOfPp => pokemon.move_slots().iter().any(|slot| slot.pp == 0),
        }
    }
}

/// When an item refuses to be taken (Showdown `onTakeItem`, DESIGN.md §39.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakeRefusal {
    /// Mail: only Knock Off, Thief and Covet take it — Thief and Covet where
    /// `ItemTransferRules::mail_stolen` says.
    Mail,
    /// Rusted Sword, Rusted Shield: not when the holder or the taker is this species, in any
    /// forme (Showdown `baseSpecies.num`).
    Species(u16),
    /// Booster Energy: not from a Paradox Pokémon (Showdown `baseSpecies.tags` holding
    /// `Paradox`: `engine::PARADOX_SPECIES`).
    Paradox,
    /// A Z-Crystal (Showdown `onTakeItem: false`, DESIGN.md §44.4): never taken, by anything.
    ZCrystal,
    /// A Mega Stone, from the species it belongs to (Showdown `!item.megaStone[source
    /// .baseSpecies.baseSpecies]`, DESIGN.md §44.3): the dex number of that species.
    MegaStone(u16),
}

impl ItemBehavior {
    /// Every Showdown callback some component of these behavior stands for.
    pub fn covered_callbacks(&self) -> Vec<&'static str> {
        effects::covered_callbacks(COMPONENTS, self)
    }

    /// These behavior without the components none of whose callbacks `declared` lists.
    pub fn restricted_to(self, declared: &[String]) -> Self {
        effects::restricted_to(COMPONENTS, self, declared)
    }
}
