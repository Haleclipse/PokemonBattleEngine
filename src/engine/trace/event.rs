//! `TraceEvent`: one thing the battle did, as the trace records it.

use crate::dex::{PokemonType, SecondaryEffect};
use crate::engine::before_move::CanMoveResult;
use crate::engine::choice::MechanicChoice;
use crate::engine::context::EffectSource;
use crate::engine::damage::HitBlockReason;
use crate::engine::modifier::{ModifierSource, ModifierStage};
use crate::engine::mutation::StatChangeBlockReason;
use crate::engine::status::StatusBlockReason;
use crate::engine::two_turn::ChargeSkipCause;
use crate::ids::{MoveId, PokemonId, PositionId, SideId};
use crate::rules::{DeclaredTarget, Fraction, ResolvedTarget, SemiInvulnerableKind};
use crate::state::{
    BattleOutcome, BattlePhase, FieldConditionKind, NonVolatileStatus, SideConditionKind, Stat,
    TerrainKind, VolatileConditionKind, WeatherKind,
};

use super::reasons::{
    AbilityChangeLine, BattleEndRule, CureReason, MoveFailReason, QueueReorderReason,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TraceEvent {
    TurnStarted {
        turn: u32,
    },
    ActionOrderResolved {
        actor: PokemonId,
        action_priority: i16,
        move_priority: i8,
        /// Tenths of a priority step (DESIGN.md §12.4).
        fractional_priority: i8,
        effective_speed: u32,
        trick_room: bool,
        tie_break: u64,
    },
    ActionQueueReordered {
        reason: QueueReorderReason,
    },
    /// A switch-in batch (the leads, simultaneous replacements, a drag) drew a SpeedTie
    /// decision for each of these Pokémon, in draw order, with the speed it shares with
    /// another: lets a replay plan the decisions from the order Showdown reported.
    SwitchInTiesDrawn {
        tied: Vec<(PokemonId, u32)>,
    },
    /// Simultaneous replacements come in in the speed order of the Pokémon they replace: these
    /// entrants drew a SpeedTie decision each, in draw order, with the speed their predecessor
    /// shares with another's — lets a replay plan the order Showdown sent them in.
    ReplacementTiesDrawn {
        tied: Vec<(PokemonId, u32)>,
    },
    /// A move asked to move a Pokémon's pending action (After You, Quash: `-activate|target|move:
    /// …`); the queue changes once the action is over.
    QueueChangeRequested {
        request: crate::state::QueueRequest,
    },
    /// A faint in a Gen 1-3 singles battle cancelled these Pokémon's remaining actions
    /// (`FaintTurnEffect`).
    ActionsCancelledByFaint {
        actors: Vec<PokemonId>,
    },
    PhaseChanged {
        from: BattlePhase,
        to: BattlePhase,
    },
    /// The turn's residual is over (Showdown's `upkeep`, printed unless the residual decided the
    /// battle): faints a count that ran out left waiting settle after it, and may decide it then
    /// (R-M11-83).
    Upkeep,
    /// An ability announced itself (`-ability`, `-activate|…|ability: …`, `[from] ability: …`):
    /// everyone sees it (DESIGN.md §47.0 item 12).
    AbilityActivated {
        source: PokemonId,
        ability: crate::ids::AbilityId,
    },
    /// An ability at work that shows itself to no one but its holder's side: Showdown says
    /// nothing (Magic Guard), marks the line `[silent]` (Natural Cure's cure), or shows it to its
    /// holder's side alone (Gen 3 Pressure); or the line names the ability's effect, not the
    /// ability (As One's Unnerve).
    AbilityAtWork {
        holder: PokemonId,
        ability: crate::ids::AbilityId,
    },
    /// Showdown `setAbility` (DESIGN.md §41.3), and what its line names (§47.0 item 16).
    AbilityChanged {
        pokemon: PokemonId,
        from: crate::ids::AbilityId,
        to: crate::ids::AbilityId,
        line: AbilityChangeLine,
    },
    /// Illusion's `onEnd`: the holder is seen as itself (`replace`, `-end|…|Illusion`), no
    /// longer as `disguise`; `sighting` what its details then show, `shown` what the disguise
    /// showed as it dropped (its species; the holder's HP, status and level).
    IllusionEnded {
        holder: PokemonId,
        disguise: PokemonId,
        sighting: crate::state::Sighting,
        shown: crate::state::Sighting,
    },
    /// Showdown `transformInto` (`-transform|user|target`, Imposter's `[from] ability:`).
    Transformed {
        user: PokemonId,
        into: PokemonId,
        by: Option<crate::ids::AbilityId>,
        /// The moves it took, which its side sees in its requests (DESIGN.md §47.0 item 13).
        copied: [Option<MoveId>; 4],
    },
    /// Showdown `formeChange` (DESIGN.md §43.2: `-formechange`, or `detailschange` for a
    /// permanent change). `keeps_ability`: a permanent change Disguise or Ice Face makes, which
    /// leaves the ability as it was (`FormeChangeKind::PermanentKeepingAbility`).
    FormeChanged {
        pokemon: PokemonId,
        species: crate::ids::SpeciesId,
        permanent: bool,
        keeps_ability: bool,
        source: EffectSource,
    },
    /// Showdown `battle.skillSwap`: `named` the two abilities the line names before the trade
    /// (the source's, the target's) — Gen 5+ between foes; Gen 4, or two partners, leave them
    /// out (`-activate|source|Skill Swap|||[of] target`).
    AbilitiesSwapped {
        source: PokemonId,
        target: PokemonId,
        named: Option<(crate::ids::AbilityId, crate::ids::AbilityId)>,
    },
    ItemActivated {
        holder: PokemonId,
        item: crate::ids::ItemId,
    },
    MechanicActivated {
        side: SideId,
        pokemon: PokemonId,
        mechanic: MechanicChoice,
    },
    /// Dynamax started or ended (DESIGN.md §44.5): Showdown's `-start|p|Dynamax` / `-end|p|Dynamax`.
    DynamaxStarted {
        pokemon: PokemonId,
    },
    DynamaxEnded {
        pokemon: PokemonId,
    },
    /// A Z-Move broke through a protection (DESIGN.md §44.4): Showdown's `-zbroken|target`, its
    /// damage quartered.
    ProtectBroken {
        target: PokemonId,
    },
    /// A Z-Move (DESIGN.md §44.4): Showdown's `-zpower|p`, and the move it runs as. `crystal`:
    /// the Z-Crystal its user holds, which the Z-Move shows (the one of its type, or the
    /// signature one for its species, R-M10-40).
    ZPower {
        actor: PokemonId,
        base: MoveId,
        z_move: MoveId,
        crystal: Option<crate::ids::ItemId>,
    },
    /// Terastallization (DESIGN.md §44.6): Showdown's `-terastallize|p|Type`.
    Terastallized {
        pokemon: PokemonId,
        tera_type: crate::dex::PokemonType,
    },
    BeforeMoveResolved {
        actor: PokemonId,
        /// The action's move as a line naming it shows it (`OwnMove`): what a `cant` naming the
        /// move reveals (Disable, Taunt, Imprison …).
        own_move: Option<MoveId>,
        result: CanMoveResult,
    },
    /// A sleeping Pokémon's BeforeMove let its `sleepUsable` move go ahead (Snore, Sleep Talk:
    /// `cant|user|slp`, then the move).
    MovesWhileAsleep {
        actor: PokemonId,
    },
    /// An Encore that took hold after the choice replaced the chosen move (Showdown
    /// `OverrideAction`).
    MoveOverridden {
        actor: PokemonId,
        chosen: MoveId,
        used: MoveId,
    },
    /// Magic Coat or Magic Bounce took a move over (`-activate` and the reflected `move` line,
    /// DESIGN.md §42.8).
    MoveReflected {
        reflector: PokemonId,
        by: EffectSource,
    },
    /// Instruct made the target use its last move at once (`-singleturn|target|move: Instruct`,
    /// DESIGN.md §42.9).
    Instructed {
        target: PokemonId,
        instructor: PokemonId,
        move_id: MoveId,
    },
    /// Showdown `faint`'s `formeRegression` (DESIGN.md §44.3): a Mega Evolution, a Primal
    /// Reversion, a `-Tera` forme or Morpeko's Terastallization goes back to the set's species
    /// as the Pokémon faints (the details change is silent).
    FormeRegressed {
        pokemon: PokemonId,
        species: crate::ids::SpeciesId,
    },
    /// Mega Evolution or Ultra Burst (DESIGN.md §44.3): the `detailschange` and `-mega` /
    /// `-burst` the forme change makes, and what the frames' species then read.
    /// `item`: the Mega Stone or Z-Crystal the line names (`-mega|p|species|Audinite`): the
    /// forme's `requiredItem`, none for Mega Rayquaza (R-M10-62).
    MegaEvolved {
        pokemon: PokemonId,
        species: crate::ids::SpeciesId,
        ultra: bool,
        item: Option<crate::ids::ItemId>,
    },
    /// Dancer danced along (`-activate|dancer|ability: Dancer`, DESIGN.md §42.9).
    DancerActivated {
        dancer: PokemonId,
        move_id: MoveId,
    },
    /// A Pledge waited for its ally's (`-waiting`, DESIGN.md §42.9).
    PledgeWaiting {
        waiting: PokemonId,
        move_id: MoveId,
    },
    /// Two Pledges combined (`-combine`): the pair's moves.
    PledgeCombined {
        users: (PokemonId, MoveId),
        move_id: MoveId,
    },
    /// Ally Switch traded two Pokémon's slots (`-swap`, DESIGN.md §42.4): the user's and its
    /// partner's.
    PositionsSwapped {
        side: crate::ids::SideId,
        pokemon: [PokemonId; 2],
    },
    /// Mimic or Sketch rewrote a move slot (DESIGN.md §42.5).
    MoveSlotsRewritten {
        pokemon: PokemonId,
        slot: usize,
        move_id: MoveId,
        by: MoveId,
        /// Gen 1 Mimic drew the move among this Pokémon's (`this.sample(target.moves)`): it is
        /// seen to have it (R-M10-43).
        drawn_from: Option<PokemonId>,
    },
    /// Snatch took a move over (`-activate|snatcher|move: Snatch|[of] user`, DESIGN.md §42.8).
    MoveSnatched {
        snatcher: PokemonId,
        from: PokemonId,
        move_id: MoveId,
    },
    /// Forewarn named one of a foe's moves (`-activate|holder|ability: Forewarn|move|[of] foe`).
    /// Gen 4's line names no foe: observers tell which only when one stands (`identified`).
    MoveForewarned {
        holder: PokemonId,
        foe: PokemonId,
        move_id: MoveId,
        identified: bool,
    },
    /// Gen 3 Sleep Talk's `cant|p|nopp|<move>`: the drawn move has no PP left.
    MovedWithoutPp {
        actor: PokemonId,
        move_id: MoveId,
    },
    MoveUsed {
        actor: PokemonId,
        move_id: MoveId,
        declared_target: Option<DeclaredTarget>,
        /// The effect that made the Pokémon use this move (Metronome, Magic Coat …): the
        /// `[from]` of its log line (DESIGN.md §42.1).
        called_by: Option<crate::state::CallSource>,
        /// The move of its own the action uses, as its line shows it (DESIGN.md §47.0 item 13):
        /// the move itself, or the one a status Z-Move (`Z-…`) or a signature one was made from;
        /// none for a call, a lock's later turn, a two-turn move's attack, Struggle, and a
        /// generic Z-Move or a Max Move, which hide the move they were made from.
        own_move: Option<MoveId>,
    },
    /// A move's use cost a PP: `move_id` the move of the slot that paid (a Max Move's or a
    /// Z-Move's base move; Gen 1's slot paying for the move it called, R-M11-105), `remaining`
    /// what it has left.
    PpSpent {
        actor: PokemonId,
        move_id: MoveId,
        remaining: u8,
    },
    /// The Pokémon's types changed (Forecast's forme, Mimicry: Showdown `-formechange`,
    /// `-start … typechange`).
    TypesChanged {
        pokemon: PokemonId,
        types: crate::state::PokemonTypes,
        source: EffectSource,
    },
    /// A type was added to the Pokémon's (Showdown `addType`, `-start … typeadd`: Forest's Curse,
    /// Trick-or-Treat), or copied with its types (Reflect Type).
    TypeAdded {
        pokemon: PokemonId,
        type_: crate::dex::PokemonType,
        source: EffectSource,
    },
    /// PP given back to a move slot (Leppa Berry, Mystery Berry).
    PpRestored {
        pokemon: PokemonId,
        move_id: MoveId,
        remaining: u8,
        source: EffectSource,
    },
    /// PP taken from a move slot by something else than its use (Grudge).
    PpReduced {
        pokemon: PokemonId,
        move_id: MoveId,
        remaining: u8,
        source: EffectSource,
    },
    /// Execution-time targeting changed the declared target: the target was gone (a random
    /// eligible foe), Follow Me, or a type-absorbing ability (Lightning Rod / Storm Drain).
    TargetRedirected {
        actor: PokemonId,
        move_id: MoveId,
        from: Option<PositionId>,
        to: PokemonId,
        by: EffectSource,
    },
    TargetsResolved {
        actor: PokemonId,
        move_id: MoveId,
        targets: Vec<ResolvedTarget>,
    },
    MoveFailed {
        actor: PokemonId,
        move_id: MoveId,
        reason: MoveFailReason,
        /// Whether Showdown says so (`-fail`, `cant`): not where a handler refused with `null`
        /// (its own line said why), nor where the generation writes nothing (R-M11-294).
        shown: bool,
        /// The Pokémon the line names: the user, but Gen 1-2's `moveHit` names the target.
        named: PokemonId,
    },
    /// Showdown `-prepare`: the action is spent charging; the attack comes next turn.
    ChargeStarted {
        actor: PokemonId,
        move_id: MoveId,
    },
    /// The charge started last turn is released: the attack goes out now.
    ChargeReleased {
        actor: PokemonId,
        move_id: MoveId,
    },
    /// Future Sight / Doom Desire foresaw an attack on `target`'s slot (`-start`, §15.22).
    FutureAttackForeseen {
        actor: PokemonId,
        target: PokemonId,
        move_id: MoveId,
    },
    /// The foreseen attack strikes whoever stands in the slot (`-end … move: Future Sight`).
    FutureAttackStruck {
        source: PokemonId,
        target: PokemonId,
        move_id: MoveId,
    },
    /// The move attacks on its first turn: the weather (Solar Beam under sun) or a Power Herb
    /// (used up, `ItemConsumed` before this) let it.
    ChargeSkipped {
        actor: PokemonId,
        move_id: MoveId,
        cause: ChargeSkipCause,
    },
    /// The target is in the air / underground and the move is not one that reaches it
    /// (Showdown `onInvulnerability` → `-miss`, before immunity, TryHit and accuracy).
    SemiInvulnerableDodged {
        actor: PokemonId,
        target: PokemonId,
        move_id: MoveId,
        kind: SemiInvulnerableKind,
        /// Whether the miss is said: not as the first failure of a split Dragon Darts, which
        /// ends the split instead (`smartTarget`).
        shown: bool,
    },
    HitBlocked {
        actor: PokemonId,
        target: PokemonId,
        move_id: MoveId,
        reason: HitBlockReason,
        /// Whether the refusal shows (`-immune`, `-activate`): a protection or Wonder Guard
        /// turning away one of Dragon Darts' split targets says nothing (Showdown: while
        /// `smartTarget` holds, R-M11-121).
        shown: bool,
    },
    AccuracyResolved {
        actor: PokemonId,
        target: PokemonId,
        move_id: MoveId,
        base_percent: Option<u8>,
        final_basis_points: u16,
    },
    AccuracyChecked {
        actor: PokemonId,
        target: PokemonId,
        move_id: MoveId,
        chance: u8,
        hit: bool,
        /// Whether a miss shows (Showdown `-miss`): not a later hit's of a `multiaccuracy` move,
        /// whose sequence ends without a word; nor a dart of a split Dragon Darts
        /// (`smartTarget`); nor a Gen 3 miss against an immune target, shown as the immunity.
        shown: bool,
    },
    OffensiveStatResolved {
        actor: PokemonId,
        target: PokemonId,
        move_id: MoveId,
        base: u32,
        /// The stat once the ability's chain modifiers are in (the chain so far).
        after_ability: u32,
        /// The stat the formula uses: the whole `ModifyAtk` / `ModifySpA` chain applied once.
        after_item: u32,
    },
    DefensiveStatResolved {
        actor: PokemonId,
        target: PokemonId,
        move_id: MoveId,
        value: u32,
    },
    ModifierApplied {
        stage: ModifierStage,
        source: ModifierSource,
        priority: i16,
        from: u32,
        to: u32,
    },
    CriticalChecked {
        actor: PokemonId,
        target: PokemonId,
        move_id: MoveId,
        chance: crate::rules::Fraction,
        critical: bool,
    },
    WeatherModifierResolved {
        actor: PokemonId,
        move_id: MoveId,
        weather: Option<WeatherKind>,
        modifier: Fraction,
    },
    StabResolved {
        actor: PokemonId,
        move_id: MoveId,
        move_type: PokemonType,
        modifier: Fraction,
    },
    TypeEffectivenessResolved {
        target: PokemonId,
        move_id: MoveId,
        move_type: PokemonType,
        modifier: Fraction,
    },
    DamageCalculated {
        actor: PokemonId,
        target: PokemonId,
        move_id: MoveId,
        base_damage: u16,
        spread_applied: bool,
        critical: bool,
        weather_modifier: Fraction,
        stab_modifier: Fraction,
        type_effectiveness: Fraction,
        burn_applied: bool,
        random_percent: u16,
        final_damage: u16,
        /// Whether the hit's word shows (`-supereffective` / `-resisted`, `-crit`): not for the
        /// damage a crash move would have dealt, reckoned for its crash (`getDamage(…, true)`).
        shown: bool,
    },
    DamageApplied {
        target: PokemonId,
        amount: u16,
        hp_before: u16,
        hp_after: u16,
        /// The max HP the HP is out of (DESIGN.md §48.4.5): a Dynamax changes it.
        max_hp: u16,
        source: EffectSource,
    },
    HealApplied {
        target: PokemonId,
        amount: u16,
        hp_before: u16,
        hp_after: u16,
        /// The max HP the HP is out of (DESIGN.md §48.4.5): a Dynamax changes it.
        max_hp: u16,
        source: EffectSource,
    },
    /// Showdown `sethp` (`-sethp`, Pain Split): the HP set outright — no damage or heal event,
    /// nothing to stop or react to it.
    HpSet {
        target: PokemonId,
        hp_before: u16,
        hp_after: u16,
        max_hp: u16,
        source: EffectSource,
    },
    /// A move's HP price (`DamageKind::Cost`), committed by `apply_damage` as `DamageApplied`
    /// would be.
    HpCostPaid {
        target: PokemonId,
        amount: u16,
        hp_before: u16,
        hp_after: u16,
        /// The max HP the HP is out of (DESIGN.md §48.4.5): a Dynamax changes it.
        max_hp: u16,
        source: EffectSource,
    },
    SubstituteDamaged {
        target: PokemonId,
        amount: u16,
        hp_before: u16,
        hp_after: u16,
        broken: bool,
    },
    StatChanged {
        target: PokemonId,
        stat: Stat,
        from: i8,
        to: i8,
        source: EffectSource,
    },
    /// ChangeBoost stage: the target's ability rewrote the requested stages (Contrary, Simple).
    StatChangeModified {
        target: PokemonId,
        stat: Stat,
        requested: i8,
        resolved: i8,
        by: EffectSource,
    },
    /// TryBoost stage: the request was refused (Clear Body …). `shown_by`: the ability or item
    /// the refusal's line names, with its holder (`-fail|p|unboost|[from] ability: Clear Body`,
    /// `-block|p|ability: Flower Veil|[of] holder`, `-ability|p|Mirror Armor`); none where it
    /// writes nothing (most refusals of a damaging move's secondary effect).
    StatChangeBlocked {
        target: PokemonId,
        stat: Stat,
        stages: i8,
        source: EffectSource,
        reason: StatChangeBlockReason,
        shown_by: Option<EffectSource>,
    },
    /// Damage resolution: a handler lowered the amount before commit (Sturdy, Focus Sash).
    DamageReduced {
        target: PokemonId,
        requested: u16,
        applied: u16,
        by: EffectSource,
    },
    /// Damage resolution: a handler refused the request (Magic Guard).
    DamagePrevented {
        target: PokemonId,
        amount: u16,
        source: EffectSource,
        by: EffectSource,
    },
    /// The holder used its item up (Showdown `useItem`: `-enditem`), or set it aside unseen
    /// (Natural Gift's `setItem('')`, no message: `seen` false).
    ItemConsumed {
        holder: PokemonId,
        item: crate::ids::ItemId,
        seen: bool,
    },
    /// An item taken from its holder (Showdown `takeItem`: Knock Off's `-enditem`, the theft's
    /// `[silent]` one followed by the thief's `-item`); `seen` false where nothing says so
    /// (Sticky Barb passing to a contact move's user).
    ItemTaken {
        holder: PokemonId,
        item: crate::ids::ItemId,
        taker: PokemonId,
        move_id: Option<MoveId>,
        seen: bool,
    },
    /// An item put in a Pokémon's hands (Showdown `setItem`: the thief's `-item`); `seen` false
    /// where nothing says so (Sticky Barb; a refused swap giving each its own back, `from`
    /// itself).
    ItemReceived {
        receiver: PokemonId,
        item: crate::ids::ItemId,
        from: PokemonId,
        seen: bool,
    },
    /// The item named itself as it took effect on its holder (Showdown `-item|holder|item`: an
    /// Air Balloon as its holder comes in or receives it), or `by` named it (Poltergeist's
    /// `-activate|target|move: Poltergeist|item`).
    ItemAnnounced {
        holder: PokemonId,
        item: crate::ids::ItemId,
        by: Option<EffectSource>,
    },
    /// A swap left the holder empty-handed, which a line shows (Trick's `-enditem|holder|item|
    /// [silent]|[from] move: Trick` for the side given nothing; its takes say nothing).
    ItemSwappedAway {
        holder: PokemonId,
        item: crate::ids::ItemId,
    },
    /// Frisk named a foe's item (Showdown `-item|holder|item|[from] ability: Frisk|[of] by`).
    /// Gen 4-5's line leaves the holder out: `identified` says whether everyone can tell it
    /// all the same (the one foe standing).
    ItemRevealed {
        holder: PokemonId,
        item: crate::ids::ItemId,
        by: PokemonId,
        identified: bool,
    },
    /// The holder ate its berry (Showdown `eatItem`: `-enditem … [eat]`), or Cud Chew had it
    /// eat the one it ate before again.
    ItemEaten {
        holder: PokemonId,
        item: crate::ids::ItemId,
    },
    /// The holder got an item back (Harvest: `-item … [from] ability: Harvest`).
    ItemRestored {
        holder: PokemonId,
        item: crate::ids::ItemId,
        source: EffectSource,
    },
    StatusApplied {
        target: PokemonId,
        status: NonVolatileStatus,
        source: EffectSource,
    },
    /// `shown_by`: the ability its line names, with its holder (`-immune|p|[from] ability:
    /// Limber`, `-block|p|ability: Sweet Veil|[of] holder`); none where it names nothing.
    StatusBlocked {
        target: PokemonId,
        status: NonVolatileStatus,
        source: EffectSource,
        reason: StatusBlockReason,
        shown_by: Option<EffectSource>,
    },
    /// A volatile condition refused by what `by` names, which says so: Own Tempo's
    /// `-immune|p|confusion`, Insomnia's `-immune|p|[from] ability: Insomnia` against Yawn, Aroma
    /// Veil's `-block|p|ability: Aroma Veil|[of] holder` (R-M11-297).
    VolatileBlocked {
        target: PokemonId,
        kind: VolatileConditionKind,
        by: EffectSource,
    },
    SecondaryEffectRolled {
        actor: PokemonId,
        affected: PokemonId,
        move_id: MoveId,
        effect: SecondaryEffect,
        chance_basis_points: u16,
        success: bool,
    },
    SecondaryEffectApplied {
        actor: PokemonId,
        affected: PokemonId,
        move_id: MoveId,
        effect: SecondaryEffect,
    },
    StatusCured {
        target: PokemonId,
        /// Whom the line names (`-curestatus|p2: Calyrex|par`): the target, or the disguise an
        /// Illusion's holder still wears off the field (it went out in it, R-M11-51).
        seen_as: PokemonId,
        status: NonVolatileStatus,
        reason: CureReason,
    },
    /// A volatile condition showed itself as its holder came to move (Showdown `-activate`):
    /// confusion still on (`-activate|p|confusion`, before the self-hit is drawn), infatuation
    /// (`-activate|p|move: Attract|[of] source`, before the 1 in 2).
    VolatileActivated {
        pokemon: PokemonId,
        kind: VolatileConditionKind,
    },
    /// The confusion self-hit; the HP change itself is the following `DamageApplied`.
    ConfusionSelfHit {
        target: PokemonId,
        damage: u16,
    },
    StatusResidual {
        target: PokemonId,
        status: NonVolatileStatus,
        damage: u16,
    },
    /// The residual scheduler is about to run one instance (ROADMAP §7.3); the order keys are
    /// the generation's, so a trace shows why Leftovers healed before poison ticked.
    ResidualEffect {
        holder: PokemonId,
        kind: crate::rules::ResidualKind,
        order: u8,
        sub_order: u8,
    },
    /// Spikes / Toxic Spikes gained a layer.
    SideConditionLayered {
        side: SideId,
        kind: SideConditionKind,
        layers: u8,
    },
    VolatileStarted {
        target: PokemonId,
        kind: VolatileConditionKind,
    },
    VolatileEnded {
        target: PokemonId,
        kind: VolatileConditionKind,
        /// Whether the observers see it end (DESIGN.md §47.0 item 13): a line (`-end`, `[silent]`
        /// too) or one that implies it (a forme change takes Autotomize's lightening); not a
        /// volatile Showdown removes with no word (Beak Blast's after the move, Snatch's as it
        /// steals, Gen 1 Bide's to a full paralysis or a self-hit).
        seen: bool,
    },
    SideConditionStarted {
        side: SideId,
        kind: SideConditionKind,
    },
    SideConditionEnded {
        side: SideId,
        kind: SideConditionKind,
    },
    /// Court Change: the two sides' conditions (all but the guards) traded places.
    SideConditionsSwapped,
    /// Baton Pass / Shed Tail: `to`, taking `from`'s place, took over its stat stages
    /// (`stages`, Baton Pass) and these volatiles — a set, so that the event is built whatever
    /// the trace keeps: what the observers saw passed on is theirs to know (DESIGN.md R-M10-26).
    PassedOn {
        from: PokemonId,
        to: PokemonId,
        stages: bool,
        volatiles: crate::state::VolatileSet,
        /// The kinds the hand-over lets through (Baton Pass's the generation's, Shed Tail's its
        /// Substitute): what observers saw on `from` goes on by kind, a trap whose trapper left
        /// unseen too (R-M10-41).
        lets_through: crate::state::VolatileSet,
    },
    /// Revival Blessing brought the fainted Pokémon back (`-heal|p2: Noibat|53/107|[from] move:
    /// Revival Blessing`): what observers see of it off the field, its HP, no status, as itself.
    Revived {
        pokemon: PokemonId,
        sighting: crate::state::Sighting,
    },
    /// Showdown `pokemon.faint()` (Explosion, Memento, Final Gambit; Perish Song's count): the
    /// HP went to 0 with no damage dealt.
    FaintedDirectly {
        pokemon: PokemonId,
        source: EffectSource,
    },
    /// Showdown `queue.cancelMove` (Gravity grounding a flyer): the actor's move this turn does
    /// not happen.
    MoveCancelled {
        actor: PokemonId,
    },
    FieldConditionStarted {
        kind: FieldConditionKind,
    },
    FieldConditionEnded {
        kind: FieldConditionKind,
    },
    WeatherChanged {
        from: Option<WeatherKind>,
        to: Option<WeatherKind>,
    },
    /// The weather's residual upkeep (Showdown `-weather X|[upkeep]`), after its tick; 0 turns
    /// means it never runs out.
    WeatherUpkeep {
        weather: WeatherKind,
        turns_remaining: u8,
    },
    /// Static / Flame Body / Poison Point rolled against the attacker of a contact hit.
    ContactReactionChecked {
        holder: PokemonId,
        attacker: PokemonId,
        ability: crate::ids::AbilityId,
        triggered: bool,
    },
    /// Shed Skin rolled at the end of the turn.
    ShedSkinChecked {
        holder: PokemonId,
        triggered: bool,
    },
    /// Sandstorm / hail chip about to be requested on a Pokémon that is not immune.
    WeatherDamage {
        target: PokemonId,
        weather: WeatherKind,
        damage: u16,
    },
    /// A type (Rock / Ground / Steel under sandstorm, Ice under hail) or being underground
    /// shields the Pokémon from the weather's chip.
    WeatherImmune {
        target: PokemonId,
        weather: WeatherKind,
    },
    TerrainChanged {
        from: Option<TerrainKind>,
        to: Option<TerrainKind>,
    },
    EntryHazardTriggered {
        side: SideId,
        target: PokemonId,
        kind: SideConditionKind,
        damage: u16,
    },
    /// A self-switch move landed; the user must be replaced before the turn continues.
    /// A multi-hit move decided how many times it will strike (before any hit lands; the
    /// sequence still stops early on a faint).
    MultiHitResolved {
        actor: PokemonId,
        target: PokemonId,
        move_id: MoveId,
        count: u8,
    },
    /// A field condition acted on `pokemon` (Showdown `-activate|p|move: Gravity`: Gravity
    /// brought it down from the air).
    FieldConditionActivated {
        pokemon: PokemonId,
        kind: FieldConditionKind,
    },
    /// A move said what it did, beyond its own line (Showdown `-activate|p|move: X|[of] q`):
    /// Gen 2-4 Beat Up's member for each hit (`of`), Trick and Switcheroo's trade, Heal Bell and
    /// Aromatherapy's cure, Haze, Power and Guard Split, Speed Swap (`of` the target), Tidy Up
    /// that cleared something, Fickle Beam's doubled power.
    MoveActivated {
        pokemon: PokemonId,
        move_id: MoveId,
        of: Option<PokemonId>,
    },
    /// `move_id` (Feint, Shadow Force, Hyperspace Hole …) took down `target`'s protection or its
    /// side's guards (Showdown `hitStepBreakProtect`: `-activate|target|move: Feint`, others'
    /// `…|[broken]`). A Z-Move going through is `ProtectBroken`'s.
    ProtectionLifted {
        target: PokemonId,
        move_id: MoveId,
    },
    /// Magnitude's magnitude, drawn as the move started (`-activate|p|move: Magnitude|N`, after
    /// its line).
    MagnitudeDrawn {
        pokemon: PokemonId,
        magnitude: u8,
    },
    /// A terrain kept something off `pokemon` and said so (Showdown `-activate|p|move: Misty
    /// Terrain`: a status move's confusion; `move: Electric Terrain`: Yawn). A status it keeps
    /// off is `StatusBlocked`'s.
    TerrainActivated {
        pokemon: PokemonId,
        terrain: TerrainKind,
    },
    /// A side condition kept something off `pokemon` and said so (Showdown `-activate|p|move:
    /// Safeguard`: a status move's confusion or Yawn refused). Sticky Web catching an entrant is
    /// `EntryHazardTriggered`'s.
    SideConditionActivated {
        pokemon: PokemonId,
        kind: SideConditionKind,
    },
    /// Perish Song's count went down as the turn ended (Showdown `-start|p|perishN`); at 0 the
    /// holder faints.
    PerishCounted {
        pokemon: PokemonId,
        count: u8,
    },
    /// A one-hit KO move's hit (`ohko_line`: Gen 1-2 any that lands, Gen 3+ one that knocks
    /// `target` out; Showdown `-ohko`).
    OneHitKnockOut {
        actor: PokemonId,
        target: PokemonId,
    },
    /// A field-wide move's `onHitField` passed over `target`, out of reach in a charge or inside
    /// Dondozo (Showdown `Invulnerability` → `-miss`: Perish Song, Teatime).
    OutOfReach {
        actor: PokemonId,
        target: PokemonId,
        move_id: MoveId,
    },
    /// A multi-hit move's sequence on `target` is over with `hits` landed (Showdown `-hitcount`,
    /// after the hit loop's faints, before its recoil): not Dragon Darts', each dart a move's
    /// hit of its own; none when no hit landed.
    HitsCounted {
        actor: PokemonId,
        target: PokemonId,
        move_id: MoveId,
        hits: u8,
    },
    /// A phazer or Red Card ordered `target` out; the drag happens at the end of the action.
    DragOutRequested {
        target: PokemonId,
        source: EffectSource,
    },
    /// Suction Cups / Ingrain refused a drag-out (Showdown `DragOut` → `-activate`).
    DragOutBlocked {
        target: PokemonId,
        by: EffectSource,
    },
    /// Protect / Detect used right after a use: 1 / counter (Showdown `StallMove`).
    ProtectChecked {
        actor: PokemonId,
        counter: u16,
        success: bool,
    },
    /// The drag: `incoming` was picked at random from the bench and replaces `target`.
    DraggedOut {
        target: PokemonId,
        incoming: PokemonId,
    },
    SwitchOutRequested {
        actor: PokemonId,
        move_id: MoveId,
    },
    Switched {
        side: SideId,
        position: PositionId,
        outgoing: Option<PokemonId>,
        incoming: PokemonId,
        /// The Pokémon observers see come in: `incoming`, or the disguise its Illusion shows.
        seen_as: PokemonId,
        /// `incoming` as it comes in, its own species included (DESIGN.md §48.4.5).
        sighting: crate::state::Sighting,
    },
    /// A lead takes its place as the battle starts (Showdown `start`'s `|switch|`, DESIGN.md
    /// R-M10-16): what `Switched` is for a Pokémon that comes in later.
    LeadSentOut {
        pokemon: PokemonId,
        position: PositionId,
        /// The Pokémon observers see come in: the lead, or the disguise its Illusion shows.
        seen_as: PokemonId,
        /// The lead as it comes in, its own species included (DESIGN.md §48.4.5).
        sighting: crate::state::Sighting,
    },
    /// The Pokémon is leaving the field (before its `SwitchOut`): what observers last see of it
    /// — under `seen_as`, the disguise, for an Illusion's holder — before a heal it takes as it
    /// goes (Regenerator), which they do not see (DESIGN.md §47.0 item 12, M10.4c).
    LeftTheField {
        pokemon: PokemonId,
        seen_as: PokemonId,
        sighting: crate::state::Sighting,
    },
    /// The Pokémon fainted where it stood: `sighting` is what observers saw of it as it fell — its
    /// Tera among it, which the faint takes away (`delete pokemon.terastallized`) while Showdown's
    /// details keep it, so one Revival Blessing brings back is seen Terastallized (R-M11-82).
    Fainted {
        pokemon: PokemonId,
        position: PositionId,
        sighting: crate::state::Sighting,
    },
    /// A rule ended the battle at the turn's end (DESIGN.md §45.7); `BattleFinished` follows.
    BattleEndedByRule {
        rule: BattleEndRule,
    },
    BattleFinished {
        outcome: BattleOutcome,
    },
}
