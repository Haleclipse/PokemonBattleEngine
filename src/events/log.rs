//! A battle's event log (DESIGN.md §48.4.5): the trace events that may show something, noted as
//! they are pushed, then rendered for every observer as control goes back to the caller — in
//! order with the disclosures the state's knowledge learns, so that each event sees what the
//! battle had shown by then.

use crate::dex::ResolvedDex;
use crate::engine::{BeforeMoveBlockReason, CanMoveResult, MoveFailReason, TraceEvent};
use crate::ids::{PokemonId, SideId};
use crate::rules::ResolvedRules;
use crate::state::{BattleState, Disclosure};
use crate::view::{Eye, Observer};

use super::record::EventRecord;
use super::render::{self, Renderer};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EventLog {
    /// The events noted since control last went back, each after the disclosures pushed before
    /// it (their count).
    pending: Vec<(usize, TraceEvent)>,
    records: Vec<EventRecord>,
    next_seq: u32,
    /// The turn the records happen in: the last one started.
    turn: u32,
    /// A `cant` a BeforeMove verdict rendered, which the move's `MoveFailed` repeats.
    cant: Option<PokemonId>,
}

/// The eyes an event is rendered for: the omniscient one, then P1's, P2's and a spectator's.
const EYES: [Eye; 4] = [
    Eye::Omniscient,
    Eye::Observer(Observer::Side(SideId::P1)),
    Eye::Observer(Observer::Side(SideId::P2)),
    Eye::Observer(Observer::Spectator),
];

impl EventLog {
    /// An empty log of a battle at `turn`.
    pub(crate) fn new(turn: u32) -> Self {
        Self {
            pending: Vec::new(),
            records: Vec::new(),
            next_seq: 0,
            turn,
            cant: None,
        }
    }

    /// Notes `event`, pushed after `disclosed` disclosures, where it may show something.
    pub(crate) fn note(&mut self, disclosed: usize, event: &TraceEvent) {
        if render::noted(event) {
            self.pending.push((disclosed, event.clone()));
        }
    }

    pub(crate) fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Renders the events noted, in order: the state's knowledge learns each one's preceding
    /// `disclosed` before it is rendered, and the rest after the last.
    pub(crate) fn render(
        &mut self,
        disclosed: &[Disclosure],
        state: &mut BattleState,
        rules: &ResolvedRules,
        dex: &ResolvedDex,
    ) {
        let visibility = &rules.conditions.volatile_visibility;
        let mut learned = 0;
        let mut pending = std::mem::take(&mut self.pending);
        for (before, event) in pending.drain(..) {
            for disclosure in &disclosed[learned..before] {
                state.knowledge.learn(*disclosure, visibility);
            }
            learned = before;
            let renderer = Renderer {
                state: &*state,
                rules,
                dex,
            };
            self.render_one(&event, &renderer);
        }
        for disclosure in &disclosed[learned..] {
            state.knowledge.learn(*disclosure, visibility);
        }
        // The list kept for the next ones.
        self.pending = pending;
    }

    fn render_one(&mut self, event: &TraceEvent, renderer: &Renderer<'_>) {
        if self.repeats(event) {
            return;
        }
        let [full, p1, p2, spectator] = EYES.map(|eye| renderer.render(event, eye));
        let Some(full) = full else {
            debug_assert!(
                [p1, p2, spectator].iter().all(Option::is_none),
                "{event:?} shown to an observer, not to the omniscient eye"
            );
            return;
        };
        self.records.push(EventRecord::new(
            self.next_seq,
            self.turn,
            full,
            [p1, p2, spectator],
        ));
        self.next_seq += 1;
    }

    /// Whether `event` repeats a line already rendered; the log keeps its own account of the
    /// turn and of a `cant` a BeforeMove verdict rendered on the way.
    fn repeats(&mut self, event: &TraceEvent) -> bool {
        match event {
            TraceEvent::TurnStarted { turn } => self.turn = *turn,
            TraceEvent::BeforeMoveResolved {
                actor,
                result: CanMoveResult::Blocked(reason),
                ..
            } if *reason != BeforeMoveBlockReason::ChoiceLock => self.cant = Some(*actor),
            // The move's failure after its `cant`: the same line.
            TraceEvent::MoveFailed {
                actor,
                reason: MoveFailReason::BeforeMove(reason),
                ..
            } if *reason != BeforeMoveBlockReason::ChoiceLock => {
                return self.cant.take() == Some(*actor);
            }
            _ => {}
        }
        false
    }

    /// The records rendered so far, leaving the log empty.
    pub(crate) fn take_records(&mut self) -> Vec<EventRecord> {
        std::mem::take(&mut self.records)
    }

    /// A log that goes on from this one's records' count and turn, empty: the battle's after a
    /// rewind.
    pub(crate) fn fresh(&self) -> Self {
        Self {
            next_seq: self.next_seq,
            ..Self::new(self.turn)
        }
    }
}
