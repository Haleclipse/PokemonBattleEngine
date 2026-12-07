//! What the observers learn as control goes back to the caller (`handed_back`): the
//! disclosures moved into the state's knowledge, and the checks on what they may see.

use crate::ids::PokemonId;

use super::engine::BattleEngine;

impl BattleEngine {
    /// Control goes back to the caller after `after`: what its events disclosed joins the state's
    /// knowledge (DESIGN.md §47.0 item 12), and debug builds check the moment is one a snapshot
    /// may be taken at.
    pub(super) fn handed_back(&mut self, after: &str) {
        // The public events, where the battle records them, render as the knowledge learns
        // (DESIGN.md §48.4.5).
        if !self
            .trace
            .render_events(&mut self.state, &self.rules, &self.dex)
        {
            for disclosure in self.trace.drain_disclosed() {
                self.state
                    .knowledge
                    .learn(disclosure, &self.rules.conditions.volatile_visibility);
            }
        }
        self.debug_assert_observable(after);
    }

    internal!(
        /// What the team preview showed before the battle (DESIGN.md §47.0 item 14), for the
        /// views: an open team sheet's item, ability and moves known of the Pokémon brought from
        /// the start. Call once, before `run_lead_switch_ins`.
        pub fn show_team_preview(&mut self, preview: crate::state::TeamPreview) {
            self.forget_request();
            self.trace.preview(&preview);
            self.state.knowledge.show_team_preview(preview);
        }
    );

    /// The state's knowledge with what the trace disclosed since control last went back (none,
    /// at any moment a caller sees): what the views and a snapshot read.
    pub(crate) fn knowledge(&self) -> std::borrow::Cow<'_, crate::state::Knowledge> {
        if self.trace.disclosed().is_empty() {
            return std::borrow::Cow::Borrowed(&self.state.knowledge);
        }
        let mut knowledge = self.state.knowledge.clone();
        self.learn_disclosed(&mut knowledge);
        std::borrow::Cow::Owned(knowledge)
    }

    /// `knowledge` (a copy of the state's) learns what the trace disclosed since control last
    /// went back.
    pub(super) fn learn_disclosed(&self, knowledge: &mut crate::state::Knowledge) {
        for disclosure in self.trace.disclosed() {
            knowledge.learn(*disclosure, &self.rules.conditions.volatile_visibility);
        }
    }

    /// Whether `pokemon` has been on the field (the state's knowledge and what the trace
    /// disclosed since control last went back).
    pub(crate) fn has_appeared(&self, pokemon: PokemonId) -> bool {
        self.state.knowledge.has_appeared(pokemon)
            || self.trace.disclosed().iter().any(|disclosure| {
                matches!(
                    disclosure,
                    crate::state::Disclosure::Appeared { seen_as, .. }
                        | crate::state::Disclosure::Unmasked { holder: seen_as, .. }
                        if *seen_as == pokemon
                )
            })
    }

    /// Every moment a battle hands control back is one a snapshot may be taken at, and so one
    /// `restore` must accept: debug builds check it after every call that advances the battle
    /// (DESIGN.md §11.2).
    pub(super) fn debug_assert_observable(&self, after: &str) {
        #[cfg(debug_assertions)]
        {
            use super::invariants;
            let admitted = invariants::phase_admits(self.state.phase, &self.pending);
            let invariants =
                invariants::validate_battle_invariants(&self.rules, &self.dex, &self.state);
            assert!(
                admitted && invariants.is_ok(),
                "an observable moment a snapshot of which restore refuses (after {after}): phase \
                 {:?}, pending {:?}, invariants {invariants:?}",
                self.state.phase,
                self.pending,
            );
        }
        #[cfg(not(debug_assertions))]
        let _ = after;
    }
}
