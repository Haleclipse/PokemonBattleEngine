//! What the action queue is ordered by and walked with: an action's priorities, the
//! fractional priority and its chances, the ties, and the move a walk of the queue finds.

use crate::dex::MoveCategory;
use crate::effects::FractionalPriority;
use crate::engine;
use crate::engine::action::{PriorityChance, QueuedAction};
use crate::engine::choice::ActionChoice;
use crate::engine::trace::TraceEvent;
use crate::ids::PokemonId;
use crate::rules::ResolvedRules;
use crate::state::BattleState;

/// An action's priorities (`BattleEngine::action_priority`): action and move priority, whether
/// Prankster boosted the move, and the category the fractional priority reads (`None` for a
/// switch or a pass, `Some(None)` for a recharge).
pub(super) struct ActionPriority {
    pub(super) action_priority: i16,
    pub(super) move_priority: i8,
    pub(super) prankster_boosted: bool,
    pub(super) category: Option<Option<MoveCategory>>,
}

/// One declared action before its priority chances are rolled.
pub(super) struct PreparedAction {
    pub(super) actor: PokemonId,
    pub(super) choice: ActionChoice,
    pub(super) action_priority: i16,
    pub(super) move_priority: i8,
    pub(super) prankster_boosted: bool,
    /// The fixed fractional priority (tenths) and the chances rolled after it, in order.
    pub(super) fractional: i8,
    pub(super) chances: Vec<PriorityChance>,
    /// The actor's Custap Berry goes off (`ItemBehavior::pinch_priority`): after the chances, a
    /// fractional priority still 0 or below becomes +0.1.
    pub(super) custap: bool,
    pub(super) speed: u32,
}

/// The turn order some choices would produce (`BattleEngine::preview_action_order`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionOrderPreview {
    /// Every priority chance the turn draws, in draw order, with the outcome it was given.
    pub chances: Vec<(PokemonId, PriorityChance, bool)>,
    /// The actions in queue order, grouped into brackets of equal keys (a bracket of more than
    /// one is settled by SpeedTie decisions).
    pub order: Vec<Vec<PokemonId>>,
    /// The actions that draw a SpeedTie decision, in draw order, each with its tie group.
    pub ties: Vec<(PokemonId, usize)>,
}

/// The fixed fractional priority of `actor`'s move action and the chances rolled after it
/// (DESIGN.md §12.4): Incense first (their generation's shift), then Stall (−0.1; in Gen 4 only
/// over a non-negative value), then the chances in handler order — Quick Draw for a damaging
/// move, Quick Claw (Gen 4+; Gen 2-3 roll once per turn instead, `action_speed`). Public: the
/// replay driver plans an instructed action's chances with it (R-M9-32).
pub fn fractional_priority(
    state: &BattleState,
    rules: &ResolvedRules,
    actor: PokemonId,
    category: Option<MoveCategory>,
) -> (i8, Vec<PriorityChance>) {
    let Some(pokemon) = state.pokemon(actor) else {
        return (0, Vec::new());
    };
    let item = engine::item_handler(state, rules, actor, |b| b.fractional_priority);
    let ability = engine::ability_handler(state, rules, pokemon, |b| b.fractional_priority);
    let mut fractional = 0;
    if item == Some(FractionalPriority::Delay) {
        fractional = rules.action_order.delay_item_tenths;
    }
    if ability == Some(FractionalPriority::Delay) && fractional >= 0 {
        fractional = -1;
    }
    let mut chances = Vec::new();
    if ability == Some(FractionalPriority::QuickDraw) && category != Some(MoveCategory::Status) {
        chances.push(PriorityChance::QuickDraw);
    }
    let delays_status =
        ability == Some(FractionalPriority::DelayStatus) && category == Some(MoveCategory::Status);
    if delays_status {
        fractional = -1;
    }
    if item == Some(FractionalPriority::QuickClaw) && !delays_status {
        chances.push(PriorityChance::QuickClaw);
    }
    (fractional, chances)
}

/// The move a walk of the queue finds `action` using (Showdown `action.move`, `QueuedMove::
/// walked_move`): the one the turn's start saw — a lock's, Struggle, the slot's — none for a Max
/// Move, a Z-Move or a recharge. An action Instruct injected, which the turn's start did not see,
/// uses its slot's move.
pub(super) fn walked_move(
    state: &BattleState,
    action: &QueuedAction,
) -> Option<crate::ids::MoveId> {
    let ActionChoice::Move { slot, .. } = action.choice else {
        return None;
    };
    if action.instructed {
        return state
            .pokemon(action.actor)
            .and_then(|pokemon| pokemon.move_slot(slot))
            .map(|slot| slot.move_id);
    }
    state
        .queued_moves
        .iter()
        .find(|queued| queued.actor == action.actor)
        .and_then(|queued| queued.walked_move())
}

/// Whether the queue's next action is a move (no switch pending: a switch always goes first).
pub(super) fn next_is_move(actions: &[QueuedAction]) -> bool {
    actions
        .iter()
        .all(|action| matches!(action.choice, ActionChoice::Move { .. }))
}

/// Whether the action at `index` shares its ordering key with another one.
pub(super) fn tied_at(keys: &[(i16, i8, i8, u32)], index: usize) -> bool {
    keys.iter()
        .enumerate()
        .any(|(other, key)| other != index && *key == keys[index])
}

/// A prepared action's fractional priority once its chances are settled: each in handler
/// order, rolled by `roll` where it applies (Quick Claw only while nothing raised the value);
/// one that goes off puts the action first in its bracket (+0.1).
pub(super) fn settle_fractional(
    action: &PreparedAction,
    mut roll: impl FnMut(PriorityChance) -> bool,
) -> i8 {
    let mut fractional = action.fractional;
    for &chance in &action.chances {
        let applies = chance != PriorityChance::QuickClaw || fractional <= 0;
        if applies && roll(chance) {
            fractional = 1;
        }
    }
    fractional
}

/// The announcement of a priority chance that went off (`-activate`).
pub(super) fn activation(actor: PokemonId, chance: PriorityChance) -> TraceEvent {
    match chance {
        PriorityChance::QuickDraw => TraceEvent::AbilityActivated {
            source: actor,
            ability: crate::ids::AbilityId::QUICK_DRAW,
        },
        PriorityChance::QuickClaw | PriorityChance::QuickClawTurn => TraceEvent::ItemActivated {
            holder: actor,
            item: crate::ids::ItemId::QUICK_CLAW,
        },
    }
}

/// A move choice without its gimmick (`ActionStep::of` split it off into its own queue entry).
pub(super) fn without_mechanic(choice: ActionChoice) -> ActionChoice {
    match choice {
        ActionChoice::Move { slot, target, .. } => ActionChoice::Move {
            slot,
            target,
            mechanic: None,
        },
        other => other,
    }
}
