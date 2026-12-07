//! A battle's event log (DESIGN.md §48.4.5): the trace events that may show something, noted as
//! they are pushed, then rendered for every observer as control goes back to the caller — in
//! order with the disclosures the state's knowledge learns, so that each event sees what the
//! battle had shown by then.

use crate::dex::ResolvedDex;
use crate::engine::{BeforeMoveBlockReason, CanMoveResult, MoveFailReason, TraceEvent};
use crate::ids::{PokemonId, PositionId, SideId};
use crate::rules::ResolvedRules;
use crate::state::{BattlePhase, BattleState, Disclosure, TeamPreview};
use crate::view::{Eye, Observer};

use super::battle_event::{BattleEvent, OwnMember};
use super::record::EventRecord;
use super::render::{self, Renderer};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EventLog {
    /// The events noted since control last went back, each after the disclosures pushed before
    /// it (their count).
    pending: Vec<(usize, TraceEvent)>,
    records: Vec<EventRecord>,
    next_seq: u32,
    /// The turn the records happen in: the last one started (0 before the first).
    turn: u32,
    /// A `cant` a BeforeMove verdict rendered, which the move's `MoveFailed` repeats.
    cant: Option<PokemonId>,
    /// The Pokémon a drag picked, whose switch-in comes next.
    dragged: Option<PokemonId>,
    /// Where the Pokémon on the field stand, as the events rendered so far left them (the
    /// position each event names one at, E3b).
    positions: Vec<(PokemonId, PositionId)>,
    /// The members' states last given, and the sequence number after them: control going back
    /// again with nothing recorded and nothing changed gives them no second time.
    members_given: Vec<(SideId, OwnMember)>,
    members_given_before: Option<u32>,
}

/// The eyes an event is rendered for: the omniscient one, then P1's, P2's and a spectator's.
const EYES: [Eye; 4] = [
    Eye::Omniscient,
    Eye::Observer(Observer::Side(SideId::P1)),
    Eye::Observer(Observer::Side(SideId::P2)),
    Eye::Observer(Observer::Spectator),
];

impl EventLog {
    /// An empty log of a battle whose turn `turn` has started (0: none yet), with these
    /// Pokémon standing where they stand, its records numbered from `next_seq`.
    pub(crate) fn new(turn: u32, positions: Vec<(PokemonId, PositionId)>, next_seq: u32) -> Self {
        Self {
            pending: Vec::new(),
            records: Vec::new(),
            next_seq,
            turn,
            cant: None,
            dragged: None,
            positions,
            members_given: Vec::new(),
            members_given_before: None,
        }
    }

    /// Notes `event`, pushed after `disclosed` disclosures, where it may show something.
    pub(crate) fn note(&mut self, disclosed: usize, event: &TraceEvent) {
        if render::noted(event) {
            self.pending.push((disclosed, event.clone()));
        }
    }

    /// Renders the events noted, in order: the state's knowledge learns each one's preceding
    /// `disclosed` before it is rendered, and the rest after the last. A battle waiting at a
    /// turn's choices it has not shown the start of shows it last (Showdown's `turn`, after the
    /// turn's end and the replacements before the request).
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
            if self.repeats(&event) {
                continue;
            }
            self.arrive(&event);
            let positions = std::mem::take(&mut self.positions);
            let renderer = Renderer {
                state: &*state,
                rules,
                dex,
                dragged: self.dragged,
                positions: &positions,
            };
            self.render_one(&event, &renderer);
            self.positions = positions;
            self.depart(&event);
            // The drag's pick came in.
            if let TraceEvent::Switched { incoming, .. } = event
                && self.dragged == Some(incoming)
            {
                self.dragged = None;
            }
        }
        for disclosure in &disclosed[learned..] {
            state.knowledge.learn(*disclosure, visibility);
        }
        // The list kept for the next ones.
        self.pending = pending;
        if state.phase == BattlePhase::TurnChoice && state.turn != self.turn {
            self.turn = state.turn;
            let started = BattleEvent::TurnStarted { turn: self.turn };
            self.push(started, [Some(started); 3]);
        }
        // A request, or the battle's end (no request, but the state a side last had of its own
        // has changed with the last turn): each side's own state with it (E4).
        if matches!(
            state.phase,
            BattlePhase::TurnChoice
                | BattlePhase::ForcedSwitch
                | BattlePhase::Revive
                | BattlePhase::Finished
        ) {
            self.members(state, rules);
        }
    }

    fn render_one(&mut self, event: &TraceEvent, renderer: &Renderer<'_>) {
        let [full, p1, p2, spectator] = EYES.map(|eye| renderer.render(event, eye));
        let Some(full) = full else {
            debug_assert!(
                [p1, p2, spectator].iter().all(Option::is_none),
                "{event:?} shown to an observer, not to the omniscient eye"
            );
            return;
        };
        self.push(full, [p1, p2, spectator]);
    }

    /// Records `event`, which `seen` renders for P1, P2 and a spectator.
    fn push(&mut self, event: BattleEvent, seen: [Option<BattleEvent>; 3]) {
        self.records
            .push(EventRecord::new(self.next_seq, self.turn, event, seen));
        self.next_seq += 1;
    }

    /// The teams as the battle starts: each side's size, public, then its members' states.
    pub(crate) fn teams(&mut self, state: &BattleState, rules: &ResolvedRules) {
        for side in [SideId::P1, SideId::P2] {
            let size = BattleEvent::TeamSize {
                side,
                size: u8::try_from(state.side(side).team.len()).unwrap_or(u8::MAX),
            };
            self.push(size, [Some(size); 3]);
        }
        self.members(state, rules);
    }

    /// Each side's members as it knows them, in its team's order, to it alone (the state a
    /// Showdown request gives a player).
    fn members(&mut self, state: &BattleState, rules: &ResolvedRules) {
        let mut members = Vec::new();
        for side in [SideId::P1, SideId::P2] {
            for pokemon in state
                .side(side)
                .team
                .iter()
                .filter_map(|id| state.pokemon(*id))
            {
                members.push((side, render::own_member(state, rules, pokemon)));
            }
        }
        if self.members_given_before == Some(self.next_seq) && self.members_given == members {
            return;
        }
        for &(side, member) in &members {
            let event = BattleEvent::MemberState { side, member };
            let seen = [SideId::P1, SideId::P2].map(|eye| (eye == side).then_some(event));
            self.push(event, [seen[0], seen[1], None]);
        }
        self.members_given = members;
        self.members_given_before = Some(self.next_seq);
    }

    /// The team preview's members, side by side in the order registered: to their side as it
    /// knows them, to the others as shown.
    pub(crate) fn preview(&mut self, preview: &TeamPreview) {
        for side in [SideId::P1, SideId::P2] {
            for member in &preview.sides[side.index()] {
                let known = BattleEvent::Previewed {
                    side,
                    sheet: render::preview_sheet(&member.known),
                };
                let shown = BattleEvent::Previewed {
                    side,
                    sheet: render::preview_sheet(&member.shown),
                };
                let seen = [
                    Observer::Side(SideId::P1),
                    Observer::Side(SideId::P2),
                    Observer::Spectator,
                ]
                .map(|observer| {
                    Some(if observer == Observer::Side(side) {
                        known
                    } else {
                        shown
                    })
                });
                self.push(known, seen);
            }
        }
    }

    /// Whether `event` repeats a line already rendered; the log keeps its own account of a
    /// `cant` a BeforeMove verdict rendered and of a drag's pick on the way.
    fn repeats(&mut self, event: &TraceEvent) -> bool {
        match event {
            TraceEvent::DraggedOut { incoming, .. } => self.dragged = Some(*incoming),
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

    pub(crate) fn records(&self) -> &[EventRecord] {
        &self.records
    }

    /// A Pokémon coming in stands where it comes in from its event on.
    fn arrive(&mut self, event: &TraceEvent) {
        let (TraceEvent::Switched {
            incoming: pokemon,
            position,
            ..
        }
        | TraceEvent::LeadSentOut {
            pokemon, position, ..
        }) = event
        else {
            return;
        };
        self.positions
            .retain(|(standing, at)| standing != pokemon && at != position);
        self.positions.push((*pokemon, *position));
    }

    /// A Pokémon leaving stands nowhere after its event; Ally Switch's two trade places.
    fn depart(&mut self, event: &TraceEvent) {
        match event {
            TraceEvent::LeftTheField { pokemon, .. } | TraceEvent::Fainted { pokemon, .. } => {
                self.positions.retain(|(standing, _)| standing != pokemon);
            }
            TraceEvent::PositionsSwapped {
                pokemon: [first, second],
                ..
            } => {
                for (standing, _) in &mut self.positions {
                    if standing == first {
                        *standing = *second;
                    } else if standing == second {
                        *standing = *first;
                    }
                }
            }
            _ => {}
        }
    }

    /// The records rendered so far, leaving the log empty.
    pub(crate) fn take_records(&mut self) -> Vec<EventRecord> {
        std::mem::take(&mut self.records)
    }

    /// A log that goes on from this one's turn, empty, its records numbered from `next_seq`,
    /// with these Pokémon standing where they stand: the battle's after a rewind.
    pub(crate) fn fresh(&self, positions: Vec<(PokemonId, PositionId)>, next_seq: u32) -> Self {
        Self::new(self.turn, positions, next_seq)
    }

    /// The sequence number the next record takes.
    pub(crate) fn next_seq(&self) -> u32 {
        self.next_seq
    }
}
