//! `BattleEngine`: the battle's state and what it is in the middle of, and the methods that
//! create, restore, snapshot and step it.

use std::sync::Arc;

use crate::dex::ResolvedDex;
use crate::engine::choice;
use crate::engine::choice::{
    ChoiceError, ChoiceOptions, ForcedSwitchChoice, LegalActions, MechanicOptions, SideChoice,
};
use crate::engine::error::{BattleError, BattleInitError};
use crate::engine::execution::{BattleSnapshot, EngineStep, PendingExecution};
use crate::engine::trace::{BattleTrace, TraceEvent, TraceMode};
use crate::ids::{PokemonId, SideId};
use crate::rules::ResolvedRules;
use crate::state::{BattlePhase, BattleState, MechanicUsage};

use super::invariants;
use super::replacements::TurnResult;

/// A battle (DESIGN.md §47): stepped with `step`, answered with the choices its requests ask
/// for. A clone is an independent battle from the same moment — the way a rollout forks one
/// without a snapshot (§47.5 item 8): the rules and the dex are shared, the state and the trace
/// copied.
#[derive(Clone)]
pub struct BattleEngine {
    pub(super) rules: Arc<ResolvedRules>,
    pub(super) dex: Arc<ResolvedDex>,
    pub(super) state: BattleState,
    pub(super) trace: BattleTrace,
    pub(super) pending: PendingExecution,
    /// The speeds the end-of-turn residual orders by while it runs (Showdown's `residual` action
    /// starts with `updateSpeed`, and every sort in it reads `pokemon.speed`): taken before
    /// anything in it runs, empty outside it — the residual never stops at a request boundary
    /// (R-M9-46).
    pub(super) residual_speeds: Vec<(PokemonId, u32)>,
    /// The active Pokémon's HP as the residual began, kept for its Emergency Exit checks, which
    /// wait for the `Update` after it (`residual_emergency_exits`, R-M11-213); empty otherwise.
    pub(super) residual_hp_before: Vec<(PokemonId, u16)>,
    /// What each side may choose at the turn's request the battle waits at (`legal_actions`),
    /// worked out at its first query and kept until the battle moves on (DESIGN.md §48.5) — as
    /// Showdown's `endTurn` fixes a request's disabled moves and traps once. Not the state's: no
    /// snapshot holds it, and every call that can change the battle forgets it
    /// (`forget_request`).
    pub(super) legal: std::sync::OnceLock<[(LegalActions, choice::Struggling); 2]>,
}

impl BattleEngine {
    internal!(
        pub fn create_new(
            rules: Arc<ResolvedRules>,
            dex: Arc<ResolvedDex>,
            mut state: BattleState,
        ) -> Result<Self, BattleInitError> {
            // A battle starts in a coherent state (invariants), as `restore` does; what a format asks
            // of the teams before it (their size, the picks, Item Clause) is the pre-battle
            // session's, on the teams as registered (DESIGN.md §11.2, §45.5).
            invariants::validate_battle_invariants(&rules, &dex, &state)?;
            // Resolve the generation's behavior registry before the battle starts, so the first
            // lookup on a battle's path is a lookup, not a resolution (DESIGN.md §25.1).
            crate::effects::BehaviorRegistry::for_generation(rules.generation);

            // Mega Rayquaza Clause (`onBegin`: `canMegaEvo = null` for a Rayquaza, DESIGN.md §45.7).
            if rules.clauses.mega_rayquaza_clause {
                let ids: Vec<PokemonId> = state.pokemon_ids().collect();
                for id in ids {
                    if let Some(pokemon) = state.pokemon_mut(id)
                        && pokemon.species == Some(crate::ids::SpeciesId::RAYQUAZA)
                    {
                        pokemon.mega_evolves_into = None;
                    }
                }
            }
            for side in &mut state.sides {
                side.mechanics.mega = usage(rules.special.mega);
                // Ultra Burst is Mega Evolution's sibling (Q1): the same rules gate, apart counted.
                side.mechanics.ultra_burst = usage(rules.special.mega);
                side.mechanics.z_move = usage(rules.special.z_move);
                side.mechanics.dynamax = usage(rules.special.dynamax);
                side.mechanics.tera = usage(rules.special.tera);
            }
            // Showdown `activeTurns` counts at the start of every turn, the first included: a lead
            // is on its first turn at 1, a Pokémon switched in mid-turn at 0 until the next turn.
            let leads: Vec<PokemonId> = state
                .sides
                .iter()
                .flat_map(|side| side.active.iter().flatten().copied())
                .collect();
            // Showdown's `BattleStart` runs for **every** Pokémon of both teams before the first
            // switch-in: the Rusted Sword's and Shield's crowned formes are fixed here (DESIGN.md
            // §43.4, the `zacian` / `zamazenta` species conditions).
            let mut trace = BattleTrace::default();
            {
                // Nobody is on the field yet — Showdown runs `onBattleStart` before the leads'
                // `switchIn` — so the Gen 5+ bench rules apply while the forme is fixed (an
                // Intrepid Sword starts only as the holder enters).
                let benched: Vec<crate::state::ActiveSlots> =
                    [crate::ids::SideId::P1, crate::ids::SideId::P2]
                        .iter()
                        .map(|side| std::mem::take(&mut state.side_mut(*side).active))
                        .collect();
                let ids: Vec<PokemonId> = state.pokemon_ids().collect();
                let mut crowned = Vec::new();
                {
                    let mut ctx = crate::engine::BattleContext::new(&mut state, &rules, &mut trace)
                        .with_dex(&dex);
                    for id in ids {
                        let Some((item, forme)) =
                            crate::effects::items::battle_start_forme(&ctx, id)
                        else {
                            continue;
                        };
                        ctx.fix_own_forme(
                            id,
                            forme,
                            crate::engine::FormeChangeKind::Base,
                            crate::engine::EffectSource::Item { pokemon: id, item },
                        );
                        crowned.push((id, item));
                    }
                }
                for (id, item) in crowned {
                    if let Some((from, to)) = crate::effects::items::crowned_move_swap(item) {
                        let Some(move_def) = dex.move_by_id(to) else {
                            continue;
                        };
                        let max_pp = crate::dex::pp_with_ups(rules.generation, move_def);
                        crate::engine::BattleContext::new(&mut state, &rules, &mut trace)
                            .swap_move(id, from, to, max_pp);
                    }
                }
                for (side, slots) in [crate::ids::SideId::P1, crate::ids::SideId::P2]
                    .into_iter()
                    .zip(benched)
                {
                    state.side_mut(side).active = slots;
                }
            }
            // Showdown's start-of-battle `endTurn` also leaves the leads no longer newly switched.
            for lead in leads {
                if let Some(pokemon) = state.pokemon_mut(lead) {
                    pokemon.active_turns = 1;
                    pokemon.history.newly_switched = false;
                }
            }
            // Gen 1 keeps each stat's in-battle value on the Pokémon (`StatRules::modified_stats`).
            if rules.stats.modified_stats {
                let ids: Vec<PokemonId> = state.pokemon_ids().collect();
                for id in ids {
                    if let Some(pokemon) = state.pokemon_mut(id)
                        && pokemon.modified_stats.is_none()
                    {
                        pokemon.modified_stats = Some(*pokemon.battle_stats());
                        pokemon.apply_status_stat_cut();
                    }
                }
            }

            let mut engine = Self {
                rules,
                dex,
                state,
                trace,
                pending: PendingExecution::Idle,
                residual_speeds: Vec::new(),
                residual_hp_before: Vec::new(),
                legal: std::sync::OnceLock::new(),
            };
            engine.handed_back("create_new");
            Ok(engine)
        }
    );

    internal!(
        pub fn try_new(
            rules: Arc<ResolvedRules>,
            dex: Arc<ResolvedDex>,
            state: BattleState,
        ) -> Result<Self, BattleInitError> {
            Self::create_new(rules, dex, state)
        }
    );

    internal!(
        /// The battle back from `snapshot`, with an empty trace that keeps every event (DESIGN.md
        /// §47.0 item 6).
        pub fn restore(
            rules: Arc<ResolvedRules>,
            dex: Arc<ResolvedDex>,
            snapshot: BattleSnapshot,
        ) -> Result<Self, BattleInitError> {
            Self::restore_with_trace_mode(rules, dex, snapshot, TraceMode::Full)
        }
    );

    internal!(
        /// The battle back from `snapshot`, with an empty trace that keeps what `mode` says.
        pub fn restore_with_trace_mode(
            rules: Arc<ResolvedRules>,
            dex: Arc<ResolvedDex>,
            snapshot: BattleSnapshot,
            mode: TraceMode,
        ) -> Result<Self, BattleInitError> {
            // A snapshot is a moment of a battle already under way: its state need not be one the
            // format admits at the start (a Trick can leave a side two of an item under Item
            // Clause), only one a battle can be in (DESIGN.md §11.2).
            invariants::validate_snapshot_integrity(&rules, &dex, &snapshot)?;
            invariants::validate_battle_invariants(&rules, &dex, &snapshot.state)?;
            Ok(Self {
                rules,
                dex,
                state: snapshot.state,
                trace: BattleTrace::with_mode(mode).numbering_from(snapshot.event_seq),
                pending: snapshot.pending,
                residual_speeds: Vec::new(),
                residual_hp_before: Vec::new(),
                legal: std::sync::OnceLock::new(),
            })
        }
    );

    /// The battle back at `snapshot`, in place (DESIGN.md §47.5 item 8): a snapshot of a
    /// battle under the same rules and dex, checked as `restore` checks one, replaces the
    /// engine's state and what it was in the middle of; the trace starts empty, in the modes it
    /// had, its public events numbered from the snapshot's.
    pub fn rewind(&mut self, snapshot: &BattleSnapshot) -> Result<(), BattleInitError> {
        self.forget_request();
        invariants::validate_snapshot_integrity(&self.rules, &self.dex, snapshot)?;
        invariants::validate_battle_invariants(&self.rules, &self.dex, &snapshot.state)?;
        self.state.clone_from(&snapshot.state);
        self.pending.clone_from(&snapshot.pending);
        self.trace = self.trace.fresh(self.positions(), snapshot.event_seq);
        self.residual_speeds.clear();
        self.residual_hp_before.clear();
        Ok(())
    }

    /// The battle from this moment, its random numbers from `seed` (DESIGN.md §48.5): a clone
    /// whose generator starts afresh — a rollout's or a search's fork, each with chance of its
    /// own, where clones would all draw the same. The same battle forked with the same seed goes
    /// on the same. A plan of random values given for a replay is not carried over.
    pub fn fork(&self, seed: u64) -> Self {
        let mut fork = self.clone();
        fork.state.rng = crate::state::BattleRng::new(seed);
        fork
    }

    pub fn snapshot(&self) -> BattleSnapshot {
        // The state's knowledge copied once, with what the trace disclosed since control last
        // went back (none, at any moment a caller sees).
        let mut state = self.state.clone();
        self.learn_disclosed(&mut state.knowledge);
        BattleSnapshot {
            state,
            pending: self.pending.clone(),
            rules_fingerprint: self.rules.fingerprint.0.clone(),
            dex_fingerprint: self.dex.fingerprint().to_owned(),
            event_seq: self.trace.next_event_seq(),
        }
    }

    internal!(
        /// Convenience constructor for examples/tests. Production callers should prefer `try_new`.
        pub fn new(rules: Arc<ResolvedRules>, dex: Arc<ResolvedDex>, state: BattleState) -> Self {
            Self::create_new(rules, dex, state).expect("invalid initial battle state")
        }
    );

    internal!(
        pub fn rules(&self) -> &ResolvedRules {
            &self.rules
        }
    );

    internal!(
        pub fn dex(&self) -> &ResolvedDex {
            &self.dex
        }
    );

    /// The battle's dex, shared (`Names`).
    pub(crate) fn shared_dex(&self) -> Arc<ResolvedDex> {
        Arc::clone(&self.dex)
    }

    internal!(
        pub fn state(&self) -> &BattleState {
            &self.state
        }
    );

    internal!(
        pub fn trace(&self) -> &BattleTrace {
            &self.trace
        }
    );

    /// What the trace keeps (DESIGN.md §47.0 item 5): every event by default.
    pub fn trace_mode(&self) -> TraceMode {
        self.trace.mode()
    }

    /// What the trace keeps from now on. The battle runs the same whatever it keeps (the
    /// engine never reads its trace, R-M10-2).
    pub fn set_trace_mode(&mut self, mode: TraceMode) {
        self.trace.set_mode(mode);
    }

    internal!(
        /// The trace's events so far, leaving it empty: a host streaming the battle's log takes
        /// them after each step.
        pub fn take_trace_events(&mut self) -> Vec<TraceEvent> {
            self.trace.take_events()
        }
    );

    /// Whether the battle records its public events (DESIGN.md §48.4.5): off by default.
    pub fn event_mode(&self) -> crate::events::EventMode {
        self.trace.event_mode()
    }

    /// Records the public events from now on, or stops (the ones not taken dropped). The
    /// trace's mode does not change them, nor they the battle. A `rewind` keeps the mode; a
    /// `restore`d battle starts with them off. Their numbers go on from the last one
    /// recorded, whatever stopped in between, and a snapshot carries them on.
    pub fn set_event_mode(&mut self, mode: crate::events::EventMode) {
        // The turn the records start in: none before the leads come in, whose events come
        // before the first turn's start (Showdown's `turn|1`).
        let started = self
            .state
            .pokemon_ids()
            .any(|pokemon| self.state.knowledge.has_appeared(pokemon));
        let turn = if started { self.state.turn } else { 0 };
        let starting = self.trace.event_mode() == crate::events::EventMode::Off;
        self.trace.set_event_mode(mode, turn, self.positions());
        // Before the battle, its events start with the team preview it showed, then the
        // teams.
        if starting && !started {
            if let Some(preview) = self.state.knowledge.team_preview() {
                self.trace.preview(preview);
            }
            self.trace.teams(&self.state, &self.rules);
        }
    }

    /// Where the Pokémon on the field stand, for the event log (DESIGN.md §48.4.5, E3b).
    fn positions(&self) -> Vec<(PokemonId, crate::ids::PositionId)> {
        let topology = self.rules.topology();
        topology
            .positions()
            .iter()
            .filter_map(|position| {
                self.state
                    .pokemon_at_position(position.id, topology)
                    .map(|pokemon| (pokemon, position.id))
            })
            .collect()
    }

    /// The public events not taken yet, in order (`take_events` takes them).
    pub fn events(&self) -> &[crate::events::EventRecord] {
        self.trace.records()
    }

    /// The public events since they were last taken, in order, each with what every observer
    /// sees of it (`EventRecord::seen_by`).
    pub fn take_events(&mut self) -> Vec<crate::events::EventRecord> {
        self.trace.take_records()
    }

    pub fn validate_choice(
        &self,
        expected_side: SideId,
        choice: &SideChoice,
    ) -> Result<(), ChoiceError> {
        choice::validate_side_choice_known(
            &self.state,
            &self.rules,
            &self.dex,
            expected_side,
            choice,
            self.known_legal_actions(expected_side),
        )
    }

    /// What `side` can choose (DESIGN.md §47.0 items 10-11): at a turn's request, the options
    /// of each of its Pokémon on the field (`engine::choice_options`) — what `validate_choice`
    /// accepts, and why a move it refuses is refused; `None` while the battle asks for something
    /// else, or is over.
    pub fn choice_options(&self, side: SideId) -> Option<ChoiceOptions> {
        (self.state.phase == BattlePhase::TurnChoice)
            .then(|| choice::choice_options(&self.state, &self.rules, &self.dex, side))
    }

    /// `choice_options`, compact (DESIGN.md §48.5): the same checks as bit masks, without the
    /// reasons a move is refused and without allocating — for a rollout, a search or a training
    /// loop that asks at every request; `None` while the battle asks for something else, or is
    /// over.
    pub fn legal_actions(&self, side: SideId) -> Option<LegalActions> {
        (self.state.phase == BattlePhase::TurnChoice).then(|| {
            let legal = self.legal.get_or_init(|| {
                [SideId::P1, SideId::P2].map(|side| {
                    choice::legal_actions_struggling(&self.state, &self.rules, &self.dex, side)
                })
            })[side.index()]
            .0
            .clone();
            debug_assert_eq!(
                legal,
                choice::legal_actions(&self.state, &self.rules, &self.dex, side),
                "a request's legal actions kept past a change"
            );
            legal
        })
    }

    /// The legal actions of the request the battle waits at, if a query has worked them out.
    fn known_legal_actions(&self, side: SideId) -> Option<&LegalActions> {
        (self.state.phase == BattlePhase::TurnChoice)
            .then(|| self.legal.get().map(|legal| &legal[side.index()].0))
            .flatten()
    }

    /// Whether `actor` must Struggle, as the turn's request found it — if a query worked the
    /// request out and `actor` is one of its actors. The choices' submission reads it while the
    /// turn starts (its phase already the resolution's): the request holds until
    /// `forget_request`.
    pub(super) fn known_struggling(&self, actor: PokemonId) -> Option<bool> {
        let side = self.state.pokemon(actor)?.side;
        let (actions, struggling) = &self.legal.get()?[side.index()];
        actions
            .actors()
            .any(|known| known.actor == actor)
            .then(|| struggling.contains(&actor))
    }

    /// The battle is about to move on: the request's legal actions no longer hold.
    pub(super) fn forget_request(&mut self) {
        self.legal = std::sync::OnceLock::new();
    }

    /// The generation gimmicks this Pokémon may ask for right now (DESIGN.md §44.9, the user's
    /// Q3 answer): a read-only view of what `validate_choice` would accept for it, so a client
    /// need not probe. Empty for a Pokémon that is not active.
    pub fn mechanic_options(&self, pokemon: PokemonId) -> MechanicOptions {
        if self
            .state
            .active_position(pokemon, &self.rules.topology)
            .is_none()
        {
            return MechanicOptions::default();
        }
        choice::mechanic_options(&self.state, &self.rules, &self.dex, pokemon)
    }

    pub fn submit_turn_choices(&mut self, choices: [SideChoice; 2]) -> Result<(), BattleError> {
        // Validated against the request's legal actions first (`submit_turn_choices_inner`),
        // forgotten once the turn starts.
        let result = self.submit_turn_choices_inner(choices);
        self.forget_request();
        self.handed_back("submit_turn_choices");
        result
    }

    pub fn step(&mut self) -> Result<EngineStep, BattleError> {
        self.forget_request();
        let result = self.step_inner();
        if let Ok(step) = &result {
            self.handed_back(match step {
                EngineStep::Progressed { .. } => "step (progressed)",
                EngineStep::Awaiting(_) => "step (awaiting)",
                EngineStep::Finished(_) => "step (finished)",
            });
        }
        result
    }

    internal!(
        pub fn resolve_turn(
            &mut self,
            choices: [SideChoice; 2],
        ) -> Result<TurnResult, BattleError> {
            self.submit_turn_choices(choices)?;
            // Drive until the next input boundary (TurnChoices / ForcedSwitch) or the end of battle.
            while let EngineStep::Progressed { .. } = self.step()? {}
            Ok(self.turn_result())
        }
    );

    pub fn resolve_forced_switches(
        &mut self,
        choices: [ForcedSwitchChoice; 2],
    ) -> Result<TurnResult, BattleError> {
        self.forget_request();
        let result = self.resolve_forced_switches_inner(choices);
        if result.is_ok() {
            self.handed_back("resolve_forced_switches");
        }
        result
    }
}

impl BattleEngine {
    pub(super) fn ensure_phase(&self, expected: BattlePhase) -> Result<(), BattleError> {
        if self.state.phase != expected {
            return Err(BattleError::WrongPhase {
                expected,
                actual: self.state.phase,
            });
        }
        Ok(())
    }

    pub(super) fn set_phase(&mut self, phase: BattlePhase) {
        if self.state.phase == phase {
            return;
        }
        let from = self.state.phase;
        self.state.phase = phase;
        self.trace
            .push(TraceEvent::PhaseChanged { from, to: phase });
    }

    pub(super) fn turn_result(&self) -> TurnResult {
        TurnResult {
            phase: self.state.phase,
            outcome: self.state.outcome,
            replacements: self.replacement_requirements(),
        }
    }
}

fn usage(enabled: bool) -> MechanicUsage {
    if enabled {
        MechanicUsage::Available
    } else {
        MechanicUsage::Unavailable
    }
}
