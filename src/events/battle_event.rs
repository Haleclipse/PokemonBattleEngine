//! What happened in a battle, as one observer sees it (DESIGN.md §48.4.5): the content of an
//! `EventRecord`.

use crate::dex::PokemonType;
use crate::ids::{AbilityId, ItemId, MoveId, PokemonId, PositionId, SideId, SpeciesId};
use crate::rules::DeclaredTarget;
use crate::state::{
    BattleOutcome, FieldConditionKind, Gender, NonVolatileStatus, SideConditionKind, Stat,
    TerrainKind, VolatileConditionKind, WeatherKind,
};
use crate::view::Hp;

/// One thing that happened, as an observer saw it: a Pokémon under the identity it showed that
/// observer (an Illusion's disguise to the ones that do not know its side), what the battle
/// showed of its item and ability. Pokémon, moves, abilities and items are named by id
/// (`BattleEngine::names`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum BattleEvent {
    /// A turn begins (Showdown's `turn`): the next request is its choices.
    TurnStarted {
        turn: u32,
    },
    /// The turn's end is over (Showdown's `upkeep`).
    TurnEnded,
    BattleEnded {
        outcome: BattleOutcome,
    },

    /// A move used (`move`); `called_by` the move or ability that called it (Metronome, Magic
    /// Bounce).
    MoveUsed {
        user: PokemonId,
        move_id: MoveId,
        target: Option<DeclaredTarget>,
        called_by: Option<Cause>,
    },
    /// The Pokémon could not act (`cant`); `move_id` the move the line names (a Disabled one).
    CantMove {
        pokemon: PokemonId,
        reason: CantReason,
        move_id: Option<MoveId>,
    },
    MoveFailed {
        user: PokemonId,
        move_id: MoveId,
        reason: FailReason,
    },
    /// A two-turn move's first turn (`-prepare`).
    MoveCharging {
        user: PokemonId,
        move_id: MoveId,
    },
    /// Future Sight or Doom Desire foresaw an attack on `target`'s position.
    FutureAttackForeseen {
        user: PokemonId,
        target: PokemonId,
        move_id: MoveId,
    },
    FutureAttackStruck {
        target: PokemonId,
        move_id: MoveId,
    },
    /// The move did not reach `target` (a protection, an immunity, an ability or item).
    MoveBlocked {
        user: PokemonId,
        target: PokemonId,
        move_id: MoveId,
        reason: BlockReason,
    },
    /// One of the Pokémon's moves was shown without its use (Forewarn, a Leppa Berry, Spite).
    MoveRevealed {
        pokemon: PokemonId,
        move_id: MoveId,
        cause: Option<Cause>,
    },
    /// Mimic or Sketch put `move_id` in one of the Pokémon's slots.
    MoveCopied {
        pokemon: PokemonId,
        move_id: MoveId,
        by: MoveId,
    },
    /// Magic Coat or Magic Bounce sent a move back.
    MoveReflected {
        pokemon: PokemonId,
        cause: Option<Cause>,
    },
    /// A move was drawn to `to` (Lightning Rod, Storm Drain).
    MoveRedirected {
        user: PokemonId,
        move_id: MoveId,
        to: PokemonId,
        cause: Option<Cause>,
    },
    /// A move slot's PP changed: `remaining` to the ones that know the Pokémon's side.
    PpChanged {
        pokemon: PokemonId,
        move_id: MoveId,
        remaining: Option<u8>,
        cause: Option<Cause>,
    },

    /// A Pokémon came in at `side`'s `position` (`switch`, `drag`).
    SwitchedIn {
        pokemon: PokemonId,
        side: SideId,
        position: PositionId,
        details: Details,
        kind: SwitchKind,
    },
    /// The Pokémon left the field (before a switch's `SwitchedIn` takes its place).
    Left {
        pokemon: PokemonId,
    },
    Fainted {
        pokemon: PokemonId,
    },
    /// Revival Blessing brought the fainted Pokémon back, off the field.
    Revived {
        pokemon: PokemonId,
        hp: Hp,
    },
    /// The Pokémon seen as `disguise` is seen as itself (`replace`).
    IllusionEnded {
        disguise: PokemonId,
        pokemon: PokemonId,
        details: Details,
    },
    /// Ally Switch traded the two Pokémon's positions (`-swap`).
    PositionsSwapped {
        side: SideId,
        pokemon: [PokemonId; 2],
    },
    /// The Pokémon lost HP, to `hp` (`-damage`).
    Damaged {
        pokemon: PokemonId,
        hp: Hp,
        cause: Option<Cause>,
    },
    /// The Pokémon gained HP, to `hp` (`-heal`; its max HP changed, for a Dynamax).
    Healed {
        pokemon: PokemonId,
        hp: Hp,
        cause: Option<Cause>,
    },
    /// The Pokémon's HP was set to `hp` (`-sethp`: Pain Split).
    HpSet {
        pokemon: PokemonId,
        hp: Hp,
        cause: Option<Cause>,
    },
    StatusApplied {
        pokemon: PokemonId,
        status: NonVolatileStatus,
        cause: Option<Cause>,
    },
    StatusCured {
        pokemon: PokemonId,
        status: NonVolatileStatus,
    },
    /// A stat stage changed by `change`, to `stage`.
    StatStageChanged {
        pokemon: PokemonId,
        stat: Stat,
        stage: i8,
        change: i8,
        cause: Option<Cause>,
    },
    /// A volatile condition started; `lasts` says how long the observer sees it.
    VolatileStarted {
        pokemon: PokemonId,
        kind: VolatileConditionKind,
        lasts: Lasts,
    },
    VolatileEnded {
        pokemon: PokemonId,
        kind: VolatileConditionKind,
    },
    /// Baton Pass or Shed Tail: `to` took over from `from`, its stat stages with it where
    /// `stages` (Baton Pass).
    VolatilesPassed {
        from: PokemonId,
        to: PokemonId,
        stages: bool,
    },
    /// The Pokémon held on with 1 HP (Sturdy, a Focus Sash, Endure).
    Endured {
        pokemon: PokemonId,
        cause: Option<Cause>,
    },
    /// The Pokémon held its ground against a drag (Suction Cups, Ingrain).
    DragBlocked {
        pokemon: PokemonId,
        cause: Option<Cause>,
    },

    /// `pokemon` became `into`: `moves` the moves it took, to the ones that know either side.
    Transformed {
        pokemon: PokemonId,
        into: PokemonId,
        moves: [Option<MoveId>; 4],
        cause: Option<Cause>,
    },
    /// A forme change, for the battle or (`permanent`) for good.
    FormeChanged {
        pokemon: PokemonId,
        species: SpeciesId,
        permanent: bool,
        cause: Option<Cause>,
    },
    /// Mega Evolution, or Ultra Burst (`ultra`); `stone` the item the line names.
    MegaEvolved {
        pokemon: PokemonId,
        species: SpeciesId,
        ultra: bool,
        stone: Option<ItemId>,
    },
    Terastallized {
        pokemon: PokemonId,
        tera_type: PokemonType,
    },
    /// A Z-Move's power (`-zpower`).
    ZPowered {
        pokemon: PokemonId,
        z_move: MoveId,
    },

    /// An ability showed itself (`-ability`, `[from] ability: …`).
    AbilityShown {
        pokemon: PokemonId,
        ability: AbilityId,
    },
    /// The Pokémon's ability became `ability` (Worry Seed, Mummy, a forme's for good).
    AbilityChanged {
        pokemon: PokemonId,
        ability: AbilityId,
        cause: Option<Cause>,
    },
    /// Skill Swap: `abilities`, `source`'s then `target`'s after the trade, where the line names
    /// them or the observer knows them.
    AbilitiesSwapped {
        source: PokemonId,
        target: PokemonId,
        abilities: Option<(AbilityId, AbilityId)>,
    },
    /// The item showed itself (an Air Balloon coming in, Frisk).
    ItemShown {
        pokemon: PokemonId,
        item: ItemId,
        cause: Option<Cause>,
    },
    /// The Pokémon came to hold `item` (Trick, Harvest).
    ItemGained {
        pokemon: PokemonId,
        item: ItemId,
        cause: Option<Cause>,
    },
    /// The item took effect (Eject Button, a Custap Berry).
    ItemActivated {
        pokemon: PokemonId,
        item: ItemId,
    },
    ItemRemoved {
        pokemon: PokemonId,
        item: ItemId,
        how: ItemLoss,
    },

    WeatherChanged {
        weather: Option<WeatherKind>,
    },
    /// The weather goes on (`-weather …|[upkeep]`).
    WeatherContinues {
        weather: WeatherKind,
    },
    TerrainChanged {
        terrain: Option<TerrainKind>,
    },
    FieldConditionStarted {
        kind: FieldConditionKind,
    },
    FieldConditionEnded {
        kind: FieldConditionKind,
    },
    SideConditionStarted {
        side: SideId,
        kind: SideConditionKind,
    },
    /// Spikes or Toxic Spikes gained a layer: `layers` now.
    SideConditionLayered {
        side: SideId,
        kind: SideConditionKind,
        layers: u8,
    },
    SideConditionEnded {
        side: SideId,
        kind: SideConditionKind,
    },
    /// Court Change traded the two sides' conditions.
    SideConditionsSwapped,
}

/// A Pokémon as an observer sees it come into view (Showdown's details and health): through an
/// Illusion, the disguise's species and gender, its own level, HP and status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub struct Details {
    pub species: Option<SpeciesId>,
    pub level: u8,
    pub gender: Gender,
    pub hp: Hp,
    pub status: Option<NonVolatileStatus>,
    pub terastallized: Option<PokemonType>,
}

/// How a Pokémon came in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum SwitchKind {
    /// A lead, as the battle starts.
    Lead,
    /// Chosen: a switch, a replacement, a U-turn's.
    Switch,
    /// Dragged out by a foe (Roar, a Red Card).
    Drag,
}

/// What an event came from (Showdown's `[from]`, with its `[of]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum Cause {
    Move {
        user: PokemonId,
        move_id: MoveId,
    },
    Ability {
        pokemon: PokemonId,
        ability: AbilityId,
    },
    Item {
        pokemon: PokemonId,
        item: ItemId,
    },
    Status(NonVolatileStatus),
    Volatile(VolatileConditionKind),
    SideCondition(SideConditionKind),
    Weather(WeatherKind),
    Terrain(TerrainKind),
}

/// Why a Pokémon could not act (`cant`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum CantReason {
    Sleep,
    Freeze,
    Paralysis,
    Flinch,
    Recharge,
    Disabled,
    Gravity,
    Taunt,
    Imprison,
    HealBlock,
    ThroatChop,
    Attract,
    /// Gen 1: a partial trap held it.
    PartiallyTrapped,
    /// Focus Punch's focus was lost to a hit.
    LostFocus,
    Truant,
    /// Its move had no PP left.
    NoPp,
    /// A volatile condition's own rule (Gen 1 Bide, Rage).
    Other,
}

/// Why a move failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum FailReason {
    /// No target to aim at (`-notarget`).
    NoTarget,
    /// It changed nothing, or its condition did not hold (`-fail`).
    Failed,
    /// An ability stopped it as it started (Damp).
    Ability {
        holder: PokemonId,
        ability: AbilityId,
    },
    /// A strong weather stopped it (Desolate Land, Primordial Sea).
    Weather(WeatherKind),
    /// Powder blew up the user's Fire move.
    Powder,
}

/// Why a move did not reach its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum BlockReason {
    /// Its type (a Ground move on a Flying type), or a Ground move on a Pokémon in the air.
    Immune,
    Protected,
    Ability(AbilityId),
    Item(ItemId),
    Substitute,
    WideGuard,
    QuickGuard,
    CraftyShield,
    MatBlock,
    /// A powder move on a Grass type.
    Powder,
    /// A one-hit KO move on a higher level or Sturdy.
    Ohko,
    PsychicTerrain,
    /// The move's own rule.
    Other,
}

/// How long an observer sees a volatile condition last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum Lasts {
    /// Until a `VolatileEnded`, or the Pokémon leaves the field.
    UntilEnded,
    /// Until the Pokémon leaves the field: its end shows nothing.
    UntilItLeaves,
    /// Until the Pokémon next acts (`-singlemove`, a recharge).
    UntilItActs,
    /// Until the turn ends (`-singleturn`).
    ForTheTurn,
}

/// How a Pokémon lost its item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum ItemLoss {
    /// Used up (`-enditem`).
    Consumed,
    /// A berry eaten.
    Eaten,
    /// Taken away (Knock Off, a theft); `by` the Pokémon that took it.
    Taken { by: PokemonId },
    /// Traded for nothing (Trick with an empty hand).
    SwappedAway,
}
