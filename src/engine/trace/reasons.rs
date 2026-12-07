//! The reasons and kinds the trace events carry: why a move failed, how an ability change
//! reads, why the queue changed, why a status went, what ended the battle.

use crate::engine::before_move::BeforeMoveBlockReason;
use crate::engine::context::ConditionApplyError;
use crate::ids::{MoveId, PokemonId};
use crate::state::WeatherKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveFailReason {
    NoLegalTarget,
    /// The dex resolved the move as `PrimaryEffect::Unsupported`; validation normally refuses it.
    Unsupported,
    BeforeMove(BeforeMoveBlockReason),
    Condition(ConditionApplyError),
    /// A status move whose effect changed nothing on any target (Showdown `-fail`).
    NoEffect,
    /// An active Pokémon's ability stopped the move before it started (Damp:
    /// `cant|holder|ability: Damp|move`).
    Ability {
        holder: crate::ids::PokemonId,
        ability: crate::ids::AbilityId,
    },
    /// A strong weather stopped the move before it started (Desolate Land a Water attack,
    /// Primordial Sea a Fire one: `-fail|user|move|[from] Desolate Land`).
    Weather(WeatherKind),
    /// Bide took the turn (§15.10): storing energy (`-activate`), or releasing it — the move
    /// itself then counts as failed (its volatile's `onBeforeMove` returns `false`).
    Bide {
        released: bool,
    },
    /// Powder (`onTryMove`): the user's Fire move blew up in its face (`-activate|user|move:
    /// Powder`).
    Powder,
    /// The move had no PP left as its turn came (Spite or Eerie Spell took it after it was
    /// chosen): Showdown `cant|user|nopp|move`.
    NoPp,
    /// Gen 1's Desync Clause Mod (`PpRules::desync_clause`): the side's last selected move is not
    /// in the slot the action paid from; the move does not go on (`-hint` lines only).
    Desync,
    /// Gen 1 (`HitRules::zero_damage_misses`): the type chart took the damage to 0, and the move
    /// misses (`-miss`).
    ZeroDamage,
    /// A heal on a target at full HP (`-fail|target|heal`, Gen 3+).
    FullHp,
}

/// What the line of an ability change names (`TraceEvent::AbilityChanged`, DESIGN.md §47.0
/// item 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbilityChangeLine {
    /// None, a forme's for good (`setAbility(species.abilities[0], …, isFromFormeChange)`): the
    /// forme's first ability, which the forme it shows has (`detailschange`), its own from then
    /// on (`baseAbility`, R-M10-40).
    Forme,
    /// None, a Transform's: the target's ability, which `Transformed` tells (DESIGN.md R-M10-40).
    Copied,
    /// Showdown `setAbility` from a move or an ability: `-ability|p|new|old|[from] effect|[of]
    /// source` (Mummy's and Lingering Aroma's `-activate|holder|ability: Mummy|p|[ability] old`):
    /// the old ability and the new, and `source`, where the line names one, has the new one —
    /// Role Play's target, Entrainment's user, Trace's target, a Receiver's fallen partner,
    /// Mummy's holder.
    Named { source: Option<PokemonId> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueReorderReason {
    DynamicSpeed,
    /// Round moved the next Round to the front (`queue.prioritizeAction`).
    Prioritized,
    /// Quash moved a Pokémon's action last.
    Quashed,
}

/// Why a major status ended outside of an explicit cure move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CureReason {
    WokeUp,
    Thawed,
    /// Shed Skin, Natural Cure.
    Ability(crate::ids::AbilityId),
    /// Heal Bell, Aromatherapy, Refresh.
    Move(MoveId),
    /// A status berry the Pokémon ate (Showdown `cureStatus()` from its `onEat`).
    Item(crate::ids::ItemId),
    /// The end-of-turn faint check (Showdown `checkFainted`: the status becomes `fnt`).
    Fainted,
}

/// The rules that end a battle at a turn's end (Showdown `maybeTriggerEndlessBattleClause`,
/// DESIGN.md §45.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BattleEndRule {
    /// Gen 1: the battle cannot progress (`FaintRules::no_progress_ties`). It is a tie.
    NoProgress,
    /// Turn 1000 is over, and the battle is a tie. This limit is always on.
    TurnLimit,
    /// Endless Battle Clause. `berry_cycling` names each side whose team started with the means
    /// to cycle restorative berries (P1, P2). Exactly one such side loses; otherwise it is a tie.
    EndlessBattle { berry_cycling: [bool; 2] },
}
