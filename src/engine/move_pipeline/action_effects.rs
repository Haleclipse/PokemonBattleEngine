//! `ActionEffects`: what a move leaves for its action to settle once it is over.

use crate::ids::{MoveId, PokemonId};

/// What a move's run asks of the action queue once the action is over (Showdown's
/// `queue.prioritizeAction` calls, DESIGN.md §48.3): a run another one started — a called move,
/// a reflection, a dance — hands them to that one (`absorb`), the action's to the battle
/// (`take_effects`), one place for every nested run.
#[derive(Debug, Default)]
pub(crate) struct ActionEffects {
    /// The ally's Pledge a Pledge waits for (`queue.prioritizeAction(action, move)`, §42.9): the
    /// engine promotes its action with this move as its `sourceEffect`.
    pub(crate) promote_pledge: Option<MoveId>,
    /// Round's `onTry` ran: the next queued use of this move goes to the front.
    pub(crate) prioritize_move: Option<MoveId>,
    /// The Pokémon whose Shell Trap a physical hit armed: their actions go to the front, the last
    /// armed first.
    pub(crate) prioritize_actors: Vec<PokemonId>,
}

impl ActionEffects {
    /// A Shell Trap holder armed (again): its action goes to the front after those armed before.
    pub(super) fn arm(&mut self, holder: PokemonId) {
        self.prioritize_actors.retain(|armed| *armed != holder);
        self.prioritize_actors.push(holder);
    }

    /// What a run this one started asked: its Pledge and Round as this one's own, the holders it
    /// armed after those this one did.
    pub(super) fn absorb(&mut self, called: ActionEffects) {
        if let Some(ally_move) = called.promote_pledge {
            self.promote_pledge = Some(ally_move);
        }
        if let Some(round) = called.prioritize_move {
            self.prioritize_move = Some(round);
        }
        for armed in called.prioritize_actors {
            self.arm(armed);
        }
    }
}
