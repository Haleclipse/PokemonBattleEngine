//! `BattleTrace`: the events a battle records, what they disclosed, and the public event
//! log where the battle keeps one.

use crate::ids::{PokemonId, PositionId};

use super::category::{TraceCategory, TraceMode};
use super::event::TraceEvent;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BattleTrace {
    events: Vec<TraceEvent>,
    mode: TraceMode,
    /// What the events since control last went back to the caller disclosed, whatever the mode
    /// keeps (DESIGN.md §47.0 item 12): the engine moves it into the state's knowledge then.
    disclosed: Vec<crate::state::Disclosure>,
    /// The public events (DESIGN.md §48.4.5), where the battle records them: noted here whatever
    /// the mode keeps, rendered as control goes back.
    log: Option<Box<crate::events::EventLog>>,
    /// The next public event's sequence number while the battle records none (the log has it
    /// while it does): a log started again, or a snapshot, numbers on from it (E6).
    event_seq: u32,
}

impl BattleTrace {
    /// An empty trace that keeps what `mode` says.
    pub fn with_mode(mode: TraceMode) -> Self {
        Self {
            events: Vec::new(),
            mode,
            disclosed: Vec::new(),
            log: None,
            event_seq: 0,
        }
    }

    /// This trace, its public events numbered from `seq` (a restored battle's).
    pub(crate) fn numbering_from(self, seq: u32) -> Self {
        Self {
            event_seq: seq,
            ..self
        }
    }

    /// An empty trace in this one's modes, the event log's turn going on and its numbers from
    /// `seq`, with these Pokémon standing where they stand: a rewound battle's.
    pub(crate) fn fresh(&self, positions: Vec<(PokemonId, PositionId)>, seq: u32) -> Self {
        Self {
            log: self
                .log
                .as_ref()
                .map(|log| Box::new(log.fresh(positions, seq))),
            ..Self::with_mode(self.mode).numbering_from(seq)
        }
    }

    /// The sequence number the next public event takes.
    pub(crate) fn next_event_seq(&self) -> u32 {
        self.log
            .as_ref()
            .map_or(self.event_seq, |log| log.next_seq())
    }

    pub fn push(&mut self, event: TraceEvent) {
        // The events that may disclose something, asked first: most push nothing here.
        debug_assert!(
            event.may_disclose() || event.disclosures() == [None, None],
            "{event:?}"
        );
        // Noted before its own disclosures, which it is rendered without (DESIGN.md §48.4.5).
        if let Some(log) = &mut self.log {
            log.note(self.disclosed.len(), &event);
        }
        if event.may_disclose() {
            self.disclosed
                .extend(event.disclosures().into_iter().flatten());
        }
        if self.mode.records(&event) {
            self.events.push(event);
        }
    }

    /// What the events disclosed and the state's knowledge has not taken in yet.
    pub fn disclosed(&self) -> &[crate::state::Disclosure] {
        &self.disclosed
    }

    /// Takes the disclosures out, for the state's knowledge (the list kept for the next ones).
    pub fn drain_disclosed(&mut self) -> std::vec::Drain<'_, crate::state::Disclosure> {
        self.disclosed.drain(..)
    }

    /// Whether the trace notes the public events (DESIGN.md §48.4.5).
    pub(crate) fn event_mode(&self) -> crate::events::EventMode {
        match self.log {
            Some(_) => crate::events::EventMode::On,
            None => crate::events::EventMode::Off,
        }
    }

    /// Notes the public events from now on (`On`, a battle whose turn `turn` has started, 0 for
    /// none yet, with these Pokémon standing where they stand), or stops, dropping the ones not
    /// taken (`Off`).
    pub(crate) fn set_event_mode(
        &mut self,
        mode: crate::events::EventMode,
        turn: u32,
        positions: Vec<(PokemonId, PositionId)>,
    ) {
        match mode {
            crate::events::EventMode::On if self.log.is_none() => {
                self.log = Some(Box::new(crate::events::EventLog::new(
                    turn,
                    positions,
                    self.event_seq,
                )));
            }
            crate::events::EventMode::On => {}
            crate::events::EventMode::Off => {
                self.event_seq = self.next_event_seq();
                self.log = None;
            }
        }
    }

    /// Renders the events noted since control last went back, the state's knowledge learning
    /// the disclosures in order with them (DESIGN.md §48.4.5); `false`, with nothing done, where
    /// the trace notes none.
    pub(crate) fn render_events(
        &mut self,
        state: &mut crate::state::BattleState,
        rules: &crate::rules::ResolvedRules,
        dex: &crate::dex::ResolvedDex,
    ) -> bool {
        let Some(log) = self.log.as_mut() else {
            return false;
        };
        log.render(&self.disclosed, state, rules, dex);
        self.disclosed.clear();
        true
    }

    /// Records the teams as the battle starts, where the trace notes the public events.
    pub(crate) fn teams(
        &mut self,
        state: &crate::state::BattleState,
        rules: &crate::rules::ResolvedRules,
    ) {
        if let Some(log) = &mut self.log {
            log.teams(state, rules);
        }
    }

    /// Records the team preview's members, where the trace notes the public events.
    pub(crate) fn preview(&mut self, preview: &crate::state::TeamPreview) {
        if let Some(log) = &mut self.log {
            log.preview(preview);
        }
    }

    /// The public events rendered and not taken yet.
    pub(crate) fn records(&self) -> &[crate::events::EventRecord] {
        self.log.as_ref().map_or(&[], |log| log.records())
    }

    /// The public events rendered so far, leaving none (empty where the trace notes none).
    pub(crate) fn take_records(&mut self) -> Vec<crate::events::EventRecord> {
        self.log
            .as_mut()
            .map(|log| log.take_records())
            .unwrap_or_default()
    }

    /// `push` for an event that allocates to be built (DESIGN.md §47.5 item 5): built only
    /// when the mode keeps `category`, the event's own (checked in debug builds).
    pub fn push_with(&mut self, category: TraceCategory, event: impl FnOnce() -> TraceEvent) {
        if self.mode.keeps(category) {
            let event = event();
            debug_assert_eq!(event.category(), category, "{event:?} filed elsewhere");
            self.events.push(event);
        }
    }

    /// Whether the trace keeps the events of `category` (what building one is worth).
    pub fn keeps(&self, category: TraceCategory) -> bool {
        self.mode.keeps(category)
    }

    pub fn mode(&self) -> TraceMode {
        self.mode
    }

    /// What the trace keeps from now on; what it holds stays.
    pub fn set_mode(&mut self, mode: TraceMode) {
        self.mode = mode;
    }

    /// The events recorded so far, leaving the trace empty: a host that streams a battle's log
    /// takes them after each step.
    pub fn take_events(&mut self) -> Vec<TraceEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn events(&self) -> &[TraceEvent] {
        &self.events
    }

    pub fn clear(&mut self) {
        self.events.clear();
    }
}
