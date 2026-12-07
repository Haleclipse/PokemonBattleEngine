//! The public events in JSON (DESIGN.md §48.4.5, E6): the event types through `Wire`, as the
//! snapshot's stable value types (§48.2.3a), so they keep no serde impl of their own. Each is a
//! serde `remote` mirror, checked field by field and variant by variant against the type itself:
//! the mirrors are generated from `battle_event.rs` (`work/m11/r299/gen_event_wire.py`), and a
//! change there fails to compile here until they are generated again.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::dex::PokemonType;
use crate::ids::{AbilityId, ItemId, MoveId, PokemonId, PositionId, SideId, SpeciesId};
use crate::rules::DeclaredTarget;
use crate::snapshot::wire::{In, Out, Wire, wire_remote};
use crate::state::{
    BattleOutcome, FieldConditionKind, Gender, NonVolatileStatus, SideConditionKind, Stat,
    TerrainKind, VolatileConditionKind, WeatherKind,
};
use crate::view::{Hp, Observer, Seen};

use super::batch::SeenEvent;
use super::battle_event::{
    BattleEvent, BlockReason, CantReason, Cause, Details, Effectiveness, FailReason, ItemLoss,
    Lasts, OwnMember, PokemonAt, PreviewSheet, SwitchKind, TurnOrder, VolatileKinds,
};

// The generated mirrors.

#[derive(Serialize, Deserialize)]
#[serde(remote = "BattleEvent")]
enum BattleEventDef {
    TeamSize {
        #[serde(with = "crate::snapshot::wire")]
        side: SideId,
        size: u8,
    },
    MemberState {
        #[serde(with = "crate::snapshot::wire")]
        side: SideId,
        #[serde(with = "crate::snapshot::wire")]
        member: OwnMember,
    },
    Previewed {
        #[serde(with = "crate::snapshot::wire")]
        side: SideId,
        #[serde(with = "crate::snapshot::wire")]
        sheet: PreviewSheet,
    },
    TurnStarted {
        turn: u32,
    },
    TurnEnded,
    BattleEnded {
        #[serde(with = "crate::snapshot::wire")]
        outcome: BattleOutcome,
    },
    MoveUsed {
        #[serde(with = "crate::snapshot::wire")]
        user: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
        #[serde(with = "crate::snapshot::wire")]
        target: Option<DeclaredTarget>,
        #[serde(with = "crate::snapshot::wire")]
        called_by: Option<Cause>,
        #[serde(with = "crate::snapshot::wire")]
        own_move: Option<MoveId>,
    },
    CantMove {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        reason: CantReason,
        #[serde(with = "crate::snapshot::wire")]
        move_id: Option<MoveId>,
    },
    MoveFailed {
        #[serde(with = "crate::snapshot::wire")]
        user: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
        #[serde(with = "crate::snapshot::wire")]
        reason: FailReason,
        #[serde(with = "crate::snapshot::wire")]
        on: PokemonAt,
    },
    MoveCharging {
        #[serde(with = "crate::snapshot::wire")]
        user: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
    },
    FutureAttackForeseen {
        #[serde(with = "crate::snapshot::wire")]
        user: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        target: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
    },
    FutureAttackStruck {
        #[serde(with = "crate::snapshot::wire")]
        target: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
    },
    MoveBlocked {
        #[serde(with = "crate::snapshot::wire")]
        user: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        target: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
        #[serde(with = "crate::snapshot::wire")]
        reason: BlockReason,
    },
    MoveRevealed {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    MoveCopied {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
        #[serde(with = "crate::snapshot::wire")]
        by: MoveId,
        #[serde(with = "crate::snapshot::wire")]
        drawn_from: Option<PokemonAt>,
    },
    MoveReflected {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    MoveRedirected {
        #[serde(with = "crate::snapshot::wire")]
        user: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
        #[serde(with = "crate::snapshot::wire")]
        to: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    PpChanged {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
        remaining: Option<u8>,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    SwitchedIn {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        side: SideId,
        #[serde(with = "crate::snapshot::wire")]
        details: Details,
        #[serde(with = "crate::snapshot::wire")]
        kind: SwitchKind,
    },
    Left {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
    },
    Fainted {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
    },
    MoveSnatched {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        from: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
    },
    Instructed {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        by: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
    },
    PledgeWaiting {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
    },
    PledgesCombined {
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
    },
    OrderChanged {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        to: TurnOrder,
    },
    FieldConditionActivated {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        kind: FieldConditionKind,
    },
    MoveActivated {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
        #[serde(with = "crate::snapshot::wire")]
        of: Option<PokemonAt>,
    },
    ProtectionLifted {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
    },
    MagnitudeDrawn {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        magnitude: u8,
    },
    TerrainActivated {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        terrain: TerrainKind,
    },
    SideConditionActivated {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        kind: SideConditionKind,
    },
    PerishCount {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        count: u8,
    },
    OneHitKo {
        #[serde(with = "crate::snapshot::wire")]
        target: PokemonAt,
    },
    VolatileActivated {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        kind: VolatileConditionKind,
    },
    SubstituteHit {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        broken: bool,
    },
    Missed {
        #[serde(with = "crate::snapshot::wire")]
        user: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        target: PokemonAt,
    },
    HitResult {
        #[serde(with = "crate::snapshot::wire")]
        target: PokemonAt,
        critical: bool,
        #[serde(with = "crate::snapshot::wire")]
        effectiveness: Effectiveness,
    },
    HitCount {
        #[serde(with = "crate::snapshot::wire")]
        target: PokemonAt,
        hits: u8,
    },
    Revived {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        side: SideId,
        #[serde(with = "crate::snapshot::wire")]
        hp: Hp,
    },
    IllusionEnded {
        #[serde(with = "crate::snapshot::wire")]
        disguise: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        details: Details,
    },
    PositionsSwapped {
        #[serde(with = "crate::snapshot::wire")]
        side: SideId,
        #[serde(with = "crate::snapshot::wire")]
        pokemon: [PokemonAt; 2],
    },
    Damaged {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        hp: Hp,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    Healed {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        hp: Hp,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    HpSet {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        hp: Hp,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    StatusApplied {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        status: NonVolatileStatus,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    StatusCured {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        status: NonVolatileStatus,
    },
    StatChangeBlocked {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        stat: Stat,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    StatusBlocked {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        status: NonVolatileStatus,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    VolatileBlocked {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        kind: VolatileConditionKind,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    TypesChanged {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        types: [Option<PokemonType>; 2],
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    TypeAdded {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        added: PokemonType,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    StatStageChanged {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        stat: Stat,
        stage: i8,
        change: i8,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    VolatileStarted {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        kind: VolatileConditionKind,
        #[serde(with = "crate::snapshot::wire")]
        lasts: Lasts,
    },
    VolatileEnded {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        kind: VolatileConditionKind,
    },
    VolatilesPassed {
        #[serde(with = "crate::snapshot::wire")]
        from: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        to: PokemonAt,
        stages: bool,
        #[serde(with = "crate::snapshot::wire")]
        kinds: VolatileKinds,
    },
    Endured {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    DragBlocked {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    Transformed {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        into: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        moves: [Option<MoveId>; 4],
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    FormeChanged {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        species: SpeciesId,
        permanent: bool,
        keeps_ability: bool,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    MegaEvolved {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        species: SpeciesId,
        ultra: bool,
        #[serde(with = "crate::snapshot::wire")]
        stone: Option<ItemId>,
    },
    Terastallized {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        tera_type: PokemonType,
    },
    ZPowered {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        z_move: MoveId,
        #[serde(with = "crate::snapshot::wire")]
        crystal: Option<ItemId>,
    },
    AbilityShown {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        ability: AbilityId,
    },
    AbilityChanged {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        ability: AbilityId,
        #[serde(with = "crate::snapshot::wire")]
        previous: Option<AbilityId>,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    AbilitiesSwapped {
        #[serde(with = "crate::snapshot::wire")]
        source: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        target: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        abilities: Option<(AbilityId, AbilityId)>,
    },
    ItemShown {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        item: ItemId,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    ItemGained {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        item: ItemId,
        #[serde(with = "crate::snapshot::wire")]
        cause: Option<Cause>,
    },
    ItemActivated {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        item: ItemId,
    },
    ItemRemoved {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        item: ItemId,
        #[serde(with = "crate::snapshot::wire")]
        how: ItemLoss,
    },
    WeatherChanged {
        #[serde(with = "crate::snapshot::wire")]
        weather: Option<WeatherKind>,
    },
    WeatherContinues {
        #[serde(with = "crate::snapshot::wire")]
        weather: WeatherKind,
    },
    TerrainChanged {
        #[serde(with = "crate::snapshot::wire")]
        terrain: Option<TerrainKind>,
    },
    FieldConditionStarted {
        #[serde(with = "crate::snapshot::wire")]
        kind: FieldConditionKind,
    },
    FieldConditionEnded {
        #[serde(with = "crate::snapshot::wire")]
        kind: FieldConditionKind,
    },
    SideConditionStarted {
        #[serde(with = "crate::snapshot::wire")]
        side: SideId,
        #[serde(with = "crate::snapshot::wire")]
        kind: SideConditionKind,
    },
    SideConditionLayered {
        #[serde(with = "crate::snapshot::wire")]
        side: SideId,
        #[serde(with = "crate::snapshot::wire")]
        kind: SideConditionKind,
        layers: u8,
    },
    SideConditionEnded {
        #[serde(with = "crate::snapshot::wire")]
        side: SideId,
        #[serde(with = "crate::snapshot::wire")]
        kind: SideConditionKind,
    },
    SideConditionsSwapped,
}
wire_remote!(BattleEvent, BattleEventDef);

#[derive(Serialize, Deserialize)]
#[serde(remote = "PokemonAt")]
struct PokemonAtDef {
    #[serde(with = "crate::snapshot::wire")]
    pokemon: PokemonId,
    #[serde(with = "crate::snapshot::wire")]
    at: Option<PositionId>,
}
wire_remote!(PokemonAt, PokemonAtDef);

#[derive(Serialize, Deserialize)]
#[serde(remote = "Details")]
struct DetailsDef {
    #[serde(with = "crate::snapshot::wire")]
    species: Option<SpeciesId>,
    level: u8,
    #[serde(with = "crate::snapshot::wire")]
    gender: Gender,
    #[serde(with = "crate::snapshot::wire")]
    hp: Hp,
    #[serde(with = "crate::snapshot::wire")]
    status: Option<NonVolatileStatus>,
    #[serde(with = "crate::snapshot::wire")]
    terastallized: Option<PokemonType>,
}
wire_remote!(Details, DetailsDef);

#[derive(Serialize, Deserialize)]
#[serde(remote = "PreviewSheet")]
struct PreviewSheetDef {
    #[serde(with = "crate::snapshot::wire")]
    species: SpeciesId,
    forme_hidden: bool,
    level: u8,
    #[serde(with = "crate::snapshot::wire")]
    gender: Gender,
    #[serde(with = "crate::snapshot::wire")]
    item: Seen<ItemId>,
    #[serde(with = "crate::snapshot::wire")]
    ability: Seen<AbilityId>,
    #[serde(with = "crate::snapshot::wire")]
    moves: Option<[Option<MoveId>; 4]>,
    #[serde(with = "crate::snapshot::wire")]
    tera_type: Seen<PokemonType>,
}
wire_remote!(PreviewSheet, PreviewSheetDef);

#[derive(Serialize, Deserialize)]
#[serde(remote = "OwnMember")]
struct OwnMemberDef {
    #[serde(with = "crate::snapshot::wire")]
    pokemon: PokemonId,
    #[serde(with = "crate::snapshot::wire")]
    at: Option<PositionId>,
    #[serde(with = "crate::snapshot::wire")]
    details: Details,
    fainted: bool,
    #[serde(with = "crate::snapshot::wire")]
    item: Option<ItemId>,
    #[serde(with = "crate::snapshot::wire")]
    ability: AbilityId,
    #[serde(with = "crate::snapshot::wire")]
    moves: [Option<(MoveId, u8, u8)>; 4],
    stages: [i8; 7],
    #[serde(with = "crate::snapshot::wire")]
    volatiles: VolatileKinds,
}
wire_remote!(OwnMember, OwnMemberDef);

#[derive(Serialize, Deserialize)]
#[serde(remote = "TurnOrder")]
enum TurnOrderDef {
    Next,
    Last,
}
wire_remote!(TurnOrder, TurnOrderDef);

#[derive(Serialize, Deserialize)]
#[serde(remote = "Effectiveness")]
enum EffectivenessDef {
    Neutral,
    Super,
    Resisted,
}
wire_remote!(Effectiveness, EffectivenessDef);

#[derive(Serialize, Deserialize)]
#[serde(remote = "SwitchKind")]
enum SwitchKindDef {
    Lead,
    Switch,
    Drag,
}
wire_remote!(SwitchKind, SwitchKindDef);

#[derive(Serialize, Deserialize)]
#[serde(remote = "Cause")]
enum CauseDef {
    Move {
        #[serde(with = "crate::snapshot::wire")]
        user: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        move_id: MoveId,
    },
    Ability {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        ability: AbilityId,
    },
    Item {
        #[serde(with = "crate::snapshot::wire")]
        pokemon: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        item: ItemId,
    },
    Status(#[serde(with = "crate::snapshot::wire")] NonVolatileStatus),
    Volatile(#[serde(with = "crate::snapshot::wire")] VolatileConditionKind),
    SideCondition(#[serde(with = "crate::snapshot::wire")] SideConditionKind),
    Weather(#[serde(with = "crate::snapshot::wire")] WeatherKind),
    Terrain(#[serde(with = "crate::snapshot::wire")] TerrainKind),
}
wire_remote!(Cause, CauseDef);

#[derive(Serialize, Deserialize)]
#[serde(remote = "CantReason")]
enum CantReasonDef {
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
    PartiallyTrapped,
    LostFocus,
    Truant,
    NoPp,
    Other,
}
wire_remote!(CantReason, CantReasonDef);

#[derive(Serialize, Deserialize)]
#[serde(remote = "FailReason")]
enum FailReasonDef {
    NoTarget,
    Failed,
    Ability {
        #[serde(with = "crate::snapshot::wire")]
        holder: PokemonAt,
        #[serde(with = "crate::snapshot::wire")]
        ability: AbilityId,
    },
    Weather(#[serde(with = "crate::snapshot::wire")] WeatherKind),
    Powder,
    FullHp,
}
wire_remote!(FailReason, FailReasonDef);

#[derive(Serialize, Deserialize)]
#[serde(remote = "BlockReason")]
enum BlockReasonDef {
    Immune,
    Protected,
    Ability(#[serde(with = "crate::snapshot::wire")] AbilityId),
    Item(#[serde(with = "crate::snapshot::wire")] ItemId),
    Substitute,
    WideGuard,
    QuickGuard,
    CraftyShield,
    MatBlock,
    Powder,
    Ohko,
    PsychicTerrain,
    HealBlock,
    Other,
}
wire_remote!(BlockReason, BlockReasonDef);

#[derive(Serialize, Deserialize)]
#[serde(remote = "Lasts")]
enum LastsDef {
    UntilEnded,
    UntilItLeaves,
    UntilItActs,
    ForTheTurn,
}
wire_remote!(Lasts, LastsDef);

#[derive(Serialize, Deserialize)]
#[serde(remote = "ItemLoss")]
enum ItemLossDef {
    Consumed,
    Eaten,
    Taken {
        #[serde(with = "crate::snapshot::wire")]
        by: PokemonAt,
    },
    SwappedAway,
}
wire_remote!(ItemLoss, ItemLossDef);

// The view's and the batch's own.

#[derive(Serialize, Deserialize)]
#[serde(remote = "Hp")]
enum HpDef {
    Exact { hp: u16, max: u16 },
    Percent(u8),
    Pixels(u8),
}
wire_remote!(Hp, HpDef);

#[derive(Serialize, Deserialize)]
#[serde(remote = "Observer")]
enum ObserverDef {
    Side(#[serde(with = "crate::snapshot::wire")] SideId),
    Spectator,
}
wire_remote!(Observer, ObserverDef);

/// What an observer knows: `{"Known": value}`, `"KnownNone"` or `"Unknown"`.
impl<T: Wire> Wire for Seen<T> {
    fn serialize_wire<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Seen::Known(value) => {
                serializer.serialize_newtype_variant("Seen", 0, "Known", &Out(value))
            }
            Seen::KnownNone => serializer.serialize_unit_variant("Seen", 1, "KnownNone"),
            Seen::Unknown => serializer.serialize_unit_variant("Seen", 2, "Unknown"),
        }
    }

    fn deserialize_wire<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(bound = "T: Wire")]
        enum Repr<T> {
            Known(In<T>),
            KnownNone,
            Unknown,
        }
        Ok(match Repr::<T>::deserialize(deserializer)? {
            Repr::Known(In(value)) => Seen::Known(value),
            Repr::KnownNone => Seen::KnownNone,
            Repr::Unknown => Seen::Unknown,
        })
    }
}

/// The kinds in the set, in their declared order.
impl Wire for VolatileKinds {
    fn serialize_wire<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let kinds: Vec<VolatileConditionKind> = self.iter().collect();
        kinds.serialize_wire(serializer)
    }

    fn deserialize_wire<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let kinds: Vec<VolatileConditionKind> = Wire::deserialize_wire(deserializer)?;
        Ok(Self(kinds.into_iter().collect()))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "SeenEvent")]
struct SeenEventDef {
    seq: u32,
    turn: u32,
    #[serde(with = "crate::snapshot::wire")]
    event: BattleEvent,
}
wire_remote!(SeenEvent, SeenEventDef);
