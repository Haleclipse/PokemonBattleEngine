//! What happened in a battle, as one observer sees it (DESIGN.md §48.4.5): the content of an
//! `EventRecord`.

use crate::dex::PokemonType;
use crate::ids::{AbilityId, ItemId, MoveId, PokemonId, PositionId, SideId, SpeciesId};
use crate::rules::DeclaredTarget;
use crate::state::{
    BattleOutcome, FieldConditionKind, Gender, NonVolatileStatus, SideConditionKind, Stat,
    TerrainKind, VolatileConditionKind, WeatherKind,
};
use crate::view::{Hp, Seen};

/// One thing that happened, as an observer saw it: a Pokémon under the identity it showed that
/// observer (an Illusion's disguise to the ones that do not know its side), what the battle
/// showed of its item and ability. Pokémon, moves, abilities and items are named by id
/// (`BattleEngine::names`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum BattleEvent {
    /// The battle starts with `size` Pokémon on `side` (Showdown's `teamsize`).
    TeamSize {
        side: SideId,
        size: u8,
    },
    /// A member of a side's team as its side knows it, to that side alone: as the battle starts,
    /// and at every request, for the whole team in its order (what Showdown's requests tell a
    /// player; DESIGN.md §48.4.5, E4).
    MemberState {
        side: SideId,
        member: OwnMember,
    },
    /// A member the team preview showed its side brought, in the order registered (Showdown's
    /// `poke`): as the observer was shown it.
    Previewed {
        side: SideId,
        sheet: PreviewSheet,
    },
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
        user: PokemonAt,
        move_id: MoveId,
        target: Option<DeclaredTarget>,
        called_by: Option<Cause>,
        /// The move of its own its action uses, as the line shows it — the move itself, or the
        /// one a status or signature Z-Move was made from; none for a call, a lock's later turn,
        /// a two-turn move's attack, Struggle, a generic Z-Move or a Max Move, and a reflection.
        own_move: Option<MoveId>,
    },
    /// The Pokémon could not act (`cant`); `move_id` the move the line names (a Disabled one).
    CantMove {
        pokemon: PokemonAt,
        reason: CantReason,
        move_id: Option<MoveId>,
    },
    /// A move failed; Shell Trap's, not sprung, ends its trap. `on` the Pokémon the failure is
    /// reported on: the user, Gen 1-2's target, the target of a heal at full HP.
    MoveFailed {
        user: PokemonAt,
        move_id: MoveId,
        reason: FailReason,
        on: PokemonAt,
    },
    /// A two-turn move's first turn (`-prepare`).
    MoveCharging {
        user: PokemonAt,
        move_id: MoveId,
    },
    /// Future Sight or Doom Desire foresaw an attack on `target`'s position.
    FutureAttackForeseen {
        user: PokemonAt,
        target: PokemonAt,
        move_id: MoveId,
    },
    FutureAttackStruck {
        target: PokemonAt,
        move_id: MoveId,
    },
    /// The move did not reach `target` (a protection, an immunity, an ability or item).
    MoveBlocked {
        user: PokemonAt,
        target: PokemonAt,
        move_id: MoveId,
        reason: BlockReason,
    },
    /// One of the Pokémon's moves was shown without its use (Forewarn, a Leppa Berry, Spite).
    MoveRevealed {
        pokemon: PokemonAt,
        move_id: MoveId,
        cause: Option<Cause>,
    },
    /// Mimic or Sketch put `move_id` in one of the Pokémon's slots.
    /// `drawn_from` the Pokémon Gen 1 Mimic drew the move among, seen to have it.
    MoveCopied {
        pokemon: PokemonAt,
        move_id: MoveId,
        by: MoveId,
        drawn_from: Option<PokemonAt>,
    },
    /// Magic Coat or Magic Bounce sent a move back.
    MoveReflected {
        pokemon: PokemonAt,
        cause: Option<Cause>,
    },
    /// A move was drawn to `to` (Lightning Rod, Storm Drain).
    MoveRedirected {
        user: PokemonAt,
        move_id: MoveId,
        to: PokemonAt,
        cause: Option<Cause>,
    },
    /// A move slot's PP changed: `remaining` to the ones that know the Pokémon's side.
    PpChanged {
        pokemon: PokemonAt,
        move_id: MoveId,
        remaining: Option<u8>,
        cause: Option<Cause>,
    },

    /// A Pokémon came in on `side`, at the position it names (`switch`, `drag`).
    SwitchedIn {
        pokemon: PokemonAt,
        side: SideId,
        details: Details,
        kind: SwitchKind,
    },
    /// The Pokémon left the field (before a switch's `SwitchedIn` takes its place).
    Left {
        pokemon: PokemonAt,
    },
    Fainted {
        pokemon: PokemonAt,
    },
    /// Snatch took `from`'s move for `pokemon` (Showdown `-activate|snatcher|move: Snatch|[of]
    /// user`).
    MoveSnatched {
        pokemon: PokemonAt,
        from: PokemonAt,
        move_id: MoveId,
    },
    /// Instruct made `pokemon` use its last move again at once (Showdown `-singleturn|p|move:
    /// Instruct|[of] user`).
    Instructed {
        pokemon: PokemonAt,
        by: PokemonAt,
        move_id: MoveId,
    },
    /// A Pledge waits for its ally's (Showdown `-waiting`).
    PledgeWaiting {
        pokemon: PokemonAt,
        move_id: MoveId,
    },
    /// Two Pledges combined into `move_id`'s effect (Showdown `-combine`).
    PledgesCombined {
        move_id: MoveId,
    },
    /// After You or Quash moved `pokemon`'s action this turn (Showdown `-activate|p|move: After
    /// You` / `move: Quash`).
    OrderChanged {
        pokemon: PokemonAt,
        to: TurnOrder,
    },
    /// A field condition acted on `pokemon` (Showdown `-activate|p|move: Gravity`: Gravity
    /// brought it down from the air).
    FieldConditionActivated {
        pokemon: PokemonAt,
        kind: FieldConditionKind,
    },
    /// `pokemon`'s move said what it did (Showdown `-activate|p|move: X|[of] q`): Gen 2-4 Beat
    /// Up's member for each hit (`of`, to its own side only while benched), Trick and
    /// Switcheroo's trade, Heal Bell and Aromatherapy's cure, Haze, Power and Guard Split, Speed
    /// Swap (`of` the target), Tidy Up that cleared something, Fickle Beam's doubled power.
    MoveActivated {
        pokemon: PokemonAt,
        move_id: MoveId,
        of: Option<PokemonAt>,
    },
    /// `move_id` (Feint, Shadow Force, Hyperspace Hole …) took down `pokemon`'s protection or
    /// its side's guards before hitting it.
    ProtectionLifted {
        pokemon: PokemonAt,
        move_id: MoveId,
    },
    /// Magnitude's magnitude (4-10), drawn as the move started.
    MagnitudeDrawn {
        pokemon: PokemonAt,
        magnitude: u8,
    },
    /// A terrain kept a status move's confusion (Misty Terrain) or Yawn (Electric Terrain) off
    /// `pokemon`.
    TerrainActivated {
        pokemon: PokemonAt,
        terrain: TerrainKind,
    },
    /// A side condition acted on `pokemon` (Showdown `-activate|p|move: X`): Sticky Web caught
    /// it as it came in, Safeguard kept a status move's confusion or Yawn off it.
    SideConditionActivated {
        pokemon: PokemonAt,
        kind: SideConditionKind,
    },
    /// Perish Song's count on `pokemon` went down to `count` as the turn ended (Showdown
    /// `-start|p|perishN`); at 0 it faints.
    PerishCount {
        pokemon: PokemonAt,
        count: u8,
    },
    /// A one-hit KO move struck `target` down (Showdown `-ohko`; Gen 1-2 also on a hit its
    /// Substitute took).
    OneHitKo {
        target: PokemonAt,
    },
    /// A volatile condition showed itself as `pokemon` came to move (Showdown `-activate`):
    /// confusion still on, infatuation.
    VolatileActivated {
        pokemon: PokemonAt,
        kind: VolatileConditionKind,
    },
    /// A hit struck `pokemon`'s Substitute (Showdown `-activate|p|Substitute|[damage]`, unless
    /// it `broken` it: the Substitute's end follows).
    SubstituteHit {
        pokemon: PokemonAt,
        broken: bool,
    },
    /// `user`'s move missed `target` (Showdown `-miss`): the accuracy roll, or a target out of
    /// reach (in the air, underground …).
    Missed {
        user: PokemonAt,
        target: PokemonAt,
    },
    /// A hit worth a word (Showdown `-supereffective` / `-resisted`, `-crit`): it was super
    /// effective or not very, or a critical hit. Neutral hits that were not critical give none.
    HitResult {
        target: PokemonAt,
        critical: bool,
        effectiveness: Effectiveness,
    },
    /// A multi-hit move's hits on `target`, once it is over (Showdown `-hitcount`).
    HitCount {
        target: PokemonAt,
        hits: u8,
    },
    /// Revival Blessing brought the fainted Pokémon back, off the field, to `side` (the one it
    /// fell as may have been a disguise).
    Revived {
        pokemon: PokemonAt,
        side: SideId,
        hp: Hp,
    },
    /// The Pokémon seen as `disguise` is seen as itself (`replace`).
    IllusionEnded {
        disguise: PokemonAt,
        pokemon: PokemonAt,
        details: Details,
    },
    /// Ally Switch traded the two Pokémon's positions (`-swap`).
    PositionsSwapped {
        side: SideId,
        pokemon: [PokemonAt; 2],
    },
    /// The Pokémon lost HP, to `hp` (`-damage`).
    Damaged {
        pokemon: PokemonAt,
        hp: Hp,
        cause: Option<Cause>,
    },
    /// The Pokémon gained HP, to `hp` (`-heal`; its max HP changed, for a Dynamax).
    Healed {
        pokemon: PokemonAt,
        hp: Hp,
        cause: Option<Cause>,
    },
    /// The Pokémon's HP was set to `hp` (`-sethp`: Pain Split).
    HpSet {
        pokemon: PokemonAt,
        hp: Hp,
        cause: Option<Cause>,
    },
    StatusApplied {
        pokemon: PokemonAt,
        status: NonVolatileStatus,
        cause: Option<Cause>,
    },
    StatusCured {
        pokemon: PokemonAt,
        status: NonVolatileStatus,
    },
    /// A stat change refused, by what `cause` names (Clear Body, a Clear Amulet, Mist).
    StatChangeBlocked {
        pokemon: PokemonAt,
        stat: Stat,
        cause: Option<Cause>,
    },
    /// A status refused, by what `cause` names (Limber, Sweet Veil).
    StatusBlocked {
        pokemon: PokemonAt,
        status: NonVolatileStatus,
        cause: Option<Cause>,
    },
    /// A volatile condition refused, by what `cause` names (Own Tempo's confusion, Insomnia's
    /// Yawn, Aroma Veil's Taunt).
    VolatileBlocked {
        pokemon: PokemonAt,
        kind: VolatileConditionKind,
        cause: Option<Cause>,
    },
    /// The Pokémon's types became `types` (Protean, Color Change, Soak).
    TypesChanged {
        pokemon: PokemonAt,
        types: [Option<PokemonType>; 2],
        cause: Option<Cause>,
    },
    /// A type added to the Pokémon's (Forest's Curse, Trick-or-Treat).
    TypeAdded {
        pokemon: PokemonAt,
        added: PokemonType,
        cause: Option<Cause>,
    },
    /// A stat stage changed by `change`, to `stage`.
    StatStageChanged {
        pokemon: PokemonAt,
        stat: Stat,
        stage: i8,
        change: i8,
        cause: Option<Cause>,
    },
    /// A volatile condition started; `lasts` says how long the observer sees it.
    VolatileStarted {
        pokemon: PokemonAt,
        kind: VolatileConditionKind,
        lasts: Lasts,
    },
    VolatileEnded {
        pokemon: PokemonAt,
        kind: VolatileConditionKind,
    },
    /// Baton Pass or Shed Tail: `to` took over from `from` — its stat stages where `stages`
    /// (Baton Pass), and the volatiles of `kinds` it left with.
    VolatilesPassed {
        from: PokemonAt,
        to: PokemonAt,
        stages: bool,
        kinds: VolatileKinds,
    },
    /// The Pokémon held on with 1 HP (Sturdy, a Focus Sash, Endure).
    Endured {
        pokemon: PokemonAt,
        cause: Option<Cause>,
    },
    /// The Pokémon held its ground against a drag (Suction Cups, Ingrain).
    DragBlocked {
        pokemon: PokemonAt,
        cause: Option<Cause>,
    },

    /// `pokemon` became `into`: `moves` the moves it took, to the ones that know either side.
    Transformed {
        pokemon: PokemonAt,
        into: PokemonAt,
        moves: [Option<MoveId>; 4],
        cause: Option<Cause>,
    },
    /// A forme change, for the battle or (`permanent`) for good.
    /// `keeps_ability`: a change for good that leaves the ability as it was (Disguise, Ice
    /// Face); any other for good brings the forme's own, which `AbilityChanged` names.
    FormeChanged {
        pokemon: PokemonAt,
        species: SpeciesId,
        permanent: bool,
        keeps_ability: bool,
        cause: Option<Cause>,
    },
    /// Mega Evolution, or Ultra Burst (`ultra`); `stone` the item the line names.
    MegaEvolved {
        pokemon: PokemonAt,
        species: SpeciesId,
        ultra: bool,
        stone: Option<ItemId>,
    },
    Terastallized {
        pokemon: PokemonAt,
        tera_type: PokemonType,
    },
    /// A Z-Move's power (`-zpower`).
    ZPowered {
        pokemon: PokemonAt,
        z_move: MoveId,
        /// The Z-Crystal the Z-Move shows.
        crystal: Option<ItemId>,
    },

    /// An ability showed itself (`-ability`, `[from] ability: …`).
    AbilityShown {
        pokemon: PokemonAt,
        ability: AbilityId,
    },
    /// The Pokémon's ability became `ability` (Worry Seed, Mummy, a forme's for good).
    /// `previous` the ability it replaced, where the line names it; none for a forme's for
    /// good, its own from then on.
    AbilityChanged {
        pokemon: PokemonAt,
        ability: AbilityId,
        previous: Option<AbilityId>,
        cause: Option<Cause>,
    },
    /// Skill Swap: `abilities`, `source`'s then `target`'s before the trade, where the line
    /// names them.
    AbilitiesSwapped {
        source: PokemonAt,
        target: PokemonAt,
        abilities: Option<(AbilityId, AbilityId)>,
    },
    /// The item showed itself (an Air Balloon coming in, Frisk).
    ItemShown {
        pokemon: PokemonAt,
        item: ItemId,
        cause: Option<Cause>,
    },
    /// The Pokémon came to hold `item` (Trick, Harvest).
    ItemGained {
        pokemon: PokemonAt,
        item: ItemId,
        cause: Option<Cause>,
    },
    /// The item took effect (Eject Button, a Custap Berry).
    ItemActivated {
        pokemon: PokemonAt,
        item: ItemId,
    },
    ItemRemoved {
        pokemon: PokemonAt,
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

/// A Pokémon an event names, as the observer sees it — its id, through an Illusion that fools
/// the observer the disguise's — and the position it stands at as the event happens, none off the
/// field. The position tells apart two Pokémon shown as one (an Illusion beside its disguise), as
/// Showdown's `p1a` does (DESIGN.md §48.4.5, E3b).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub struct PokemonAt {
    pub pokemon: PokemonId,
    pub at: Option<PositionId>,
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

/// A member a team preview showed (`view::PreviewedView`): its species — the base species where
/// the preview hid its forme — level and gender; its item where the preview marks it, and an open
/// team sheet's item, ability, moves and Tera type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub struct PreviewSheet {
    pub species: SpeciesId,
    pub forme_hidden: bool,
    pub level: u8,
    pub gender: Gender,
    pub item: Seen<ItemId>,
    pub ability: Seen<AbilityId>,
    /// All its moves, in order, under an open team sheet.
    pub moves: Option<[Option<MoveId>; 4]>,
    pub tera_type: Seen<PokemonType>,
}

/// A member of a side's team as its side knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub struct OwnMember {
    pub pokemon: PokemonId,
    /// Where it stands; none off the field.
    pub at: Option<PositionId>,
    pub details: Details,
    pub fainted: bool,
    pub item: Option<ItemId>,
    pub ability: AbilityId,
    /// Its move slots, in order: each move with its PP and max PP.
    pub moves: [Option<(MoveId, u8, u8)>; 4],
    /// Its stat stages (attack, defense, special attack, special defense, speed, accuracy,
    /// evasion): none off the field.
    pub stages: [i8; 7],
    pub volatiles: VolatileKinds,
}

/// Where After You or Quash put an action in the turn's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum TurnOrder {
    /// Next (After You).
    Next,
    /// Last (Quash).
    Last,
}

/// How effective a hit was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum Effectiveness {
    Neutral,
    /// Super effective.
    Super,
    /// Not very effective.
    Resisted,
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
        user: PokemonAt,
        move_id: MoveId,
    },
    Ability {
        pokemon: PokemonAt,
        ability: AbilityId,
    },
    Item {
        pokemon: PokemonAt,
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
    /// Focus Punch's focus was lost to a hit: the focus is gone.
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
        holder: PokemonAt,
        ability: AbilityId,
    },
    /// A strong weather stopped it (Desolate Land, Primordial Sea), or kept a weather move's
    /// weather off (Delta Stream too).
    Weather(WeatherKind),
    /// Powder blew up the user's Fire move.
    Powder,
    /// The target it would heal is at full HP (`-fail|target|heal`): a notice, the move failed
    /// or not as its result says (Swallow's does not from Gen 8).
    FullHp,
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
    /// The target's Heal Block kept the move's heal off it (Pollen Puff on an ally).
    HealBlock,
    /// The move's own rule.
    Other,
}

/// A set of volatile condition kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VolatileKinds(pub(crate) crate::state::VolatileSet);

impl VolatileKinds {
    #[must_use]
    pub fn contains(&self, kind: VolatileConditionKind) -> bool {
        self.0.contains(kind)
    }

    /// The kinds in the set, in their declared order.
    pub fn iter(&self) -> impl Iterator<Item = VolatileConditionKind> + '_ {
        VolatileConditionKind::WIRE_VARIANTS
            .iter()
            .copied()
            .filter(|kind| self.0.contains(*kind))
    }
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
    Taken { by: PokemonAt },
    /// Traded for nothing (Trick with an empty hand).
    SwappedAway,
}
