//! A battle through the stable API alone (DESIGN.md §47.5): the pre-battle session, the first
//! request, a fork by clone, a snapshot rewound, a team the format refuses, many battles of a
//! format made once and of teams validated once (§48.5), and a battle's events from its start
//! (§48.4.5, E6).

mod common;

use common::{library, next_request, started, started_seeded, teams};
use pokemon_battle_engine::events::{BattleEvent, EventBatch, EventMode};
use pokemon_battle_engine::view::Observer;
use pokemon_battle_engine::{
    BattleRequest, BattleSession, EngineStep, ProblemKind, SessionError, SessionFormat,
    SessionRequest, SetField, SideId, TeamChoice, TraceMode,
};

#[test]
fn a_session_starts_a_battle_that_asks_for_turn_choices() {
    let mut engine = started("gen9ou");
    assert!(matches!(
        next_request(&mut engine),
        EngineStep::Awaiting(BattleRequest::TurnChoices { .. })
    ));
}

#[test]
fn a_clone_is_a_battle_of_its_own() {
    let mut engine = started("gen9ou");
    let mut fork = engine.clone();
    fork.set_trace_mode(TraceMode::Off);
    assert_eq!(fork.trace_mode(), TraceMode::Off);
    assert_eq!(engine.trace_mode(), TraceMode::Full);
    assert_eq!(next_request(&mut fork), next_request(&mut engine));
}

#[test]
fn a_snapshot_rewinds_the_battle_in_place() {
    let mut engine = started("gen9ou");
    let start = engine.snapshot();
    let first = next_request(&mut engine);
    engine.rewind(&start).expect("a snapshot of this battle");
    assert_eq!(next_request(&mut engine), first);
}

#[test]
fn a_team_the_format_refuses_is_reported() {
    let format = SessionFormat::new(library(), "gen9ou").expect("gen9ou");
    let mut session = BattleSession::new(format, 7);
    let mut sets = teams("gen9ou").remove(0);
    sets[0].moves = vec!["Not A Move".to_string()];
    match session.register(SideId::P1, sets) {
        Err(SessionError::Team { side, problems }) => {
            assert_eq!(side, SideId::P1);
            // The invalid move, where it stands: the first set's first move.
            assert!(
                problems
                    .iter()
                    .any(|problem| problem.kind == ProblemKind::Invalid
                        && problem.location.set == Some(0)
                        && problem.location.field == Some(SetField::Move(0)))
            );
        }
        other => panic!("not refused: {other:?}"),
    }
}

/// A host's many battles: the format made once and cloned for each session, each team validated
/// once and registered as it is — the battle each seed starts is the one `register` starts.
#[test]
fn many_battles_of_a_format_made_once_and_teams_validated_once() {
    let format = SessionFormat::new(library(), "gen9vgc2025regi").expect("a target format");
    let validated: Vec<_> = teams("gen9vgc2025regi")
        .into_iter()
        .map(|sets| format.validate_team(sets).expect("a team Showdown admits"))
        .collect();
    for seed in [7, 8, 9] {
        let mut session = BattleSession::new(format.clone(), seed);
        for (side, team) in [SideId::P1, SideId::P2].into_iter().zip(&validated) {
            session
                .register_validated(side, team.clone())
                .expect("the format's own team");
        }
        if let SessionRequest::Choose { sides, .. } = session.request() {
            for side in sides {
                session
                    .choose(side, TeamChoice::default())
                    .expect("the team's own order");
            }
        }
        let engine = session.engine().expect("the battle");
        assert_eq!(
            engine.snapshot(),
            started_seeded("gen9vgc2025regi", seed).snapshot()
        );
    }
}

#[test]
fn a_session_records_its_battles_events_from_the_start() {
    let format = SessionFormat::new(library(), "gen9ou").expect("a format");
    let mut session = BattleSession::new(format, 7);
    session.set_event_mode(EventMode::On);
    for (side, sets) in [SideId::P1, SideId::P2].into_iter().zip(teams("gen9ou")) {
        session
            .register(side, sets)
            .expect("a team Showdown admits");
    }
    if let SessionRequest::Choose { sides, .. } = session.request() {
        for side in sides {
            session
                .choose(side, TeamChoice::default())
                .expect("the team's own order");
        }
    }
    let mut engine = session.engine().expect("the battle").clone();
    assert_eq!(engine.event_mode(), EventMode::On);
    next_request(&mut engine);
    let records = engine.take_events();
    // The preview shown, the teams, then each side's lead coming in, numbered from 0.
    assert_eq!(records.first().map(|record| record.seq()), Some(0));
    let position = |matches: fn(&BattleEvent) -> bool| {
        records
            .iter()
            .position(|record| matches(record.omniscient()))
            .expect("the event")
    };
    let previewed = position(|event| matches!(event, BattleEvent::Previewed { .. }));
    let team_size = position(|event| matches!(event, BattleEvent::TeamSize { .. }));
    let lead = position(|event| matches!(event, BattleEvent::SwitchedIn { .. }));
    assert!(previewed < team_size && team_size < lead, "{records:?}");
    let spectator = EventBatch::seen_by(&records, Observer::Spectator);
    let leads = spectator
        .events()
        .iter()
        .filter(|event| matches!(event.event, BattleEvent::SwitchedIn { .. }))
        .count();
    assert_eq!(leads, 2);
}
