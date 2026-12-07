//! The public events (DESIGN.md §48.4.5, E1-E2): the trace's events rendered for every observer
//! by the views' rules. Recording them changes nothing in the battle, they follow one another
//! turn by turn, and each observer's copy is what its eye may see — a foe's HP as the format
//! shares it, its PP and the moves its Transform took never, a volatile no line shows never, an
//! Illusion's disguise to the ones it fools.

#[path = "support/choices.rs"]
mod choices;
#[path = "support/policy.rs"]
mod policy;

use std::sync::Arc;

use pokemon_battle_engine::BattleEngine;
use pokemon_battle_engine::dex::{DexResolver, PokemonSet, build_pokemon};
use pokemon_battle_engine::engine::{ActionChoice, EngineStep, SideChoice, SlotChoice, TraceEvent};
use pokemon_battle_engine::events::{
    BattleEvent, EventBatch, EventBatchError, EventMode, EventRecord, Lasts, PokemonAt, SwitchKind,
};
use pokemon_battle_engine::ids::{MoveId, MoveSlot, PokemonId, SideId};
use pokemon_battle_engine::rules::{DeclaredTarget, RulesResolver};
use pokemon_battle_engine::spec::{BattleMode, BattleSpec, Generation};
use pokemon_battle_engine::state::{BattleState, SideState, Stat, VolatileConditionKind};
use pokemon_battle_engine::view::{Hp, Observer};
use policy::{Policy, advance, start_battle};

/// Singles and doubles, of the newest generation and of older ones.
const FORMATS: [&str; 8] = [
    "gen9ou",
    "gen9vgc2025regi",
    "gen8ou",
    "gen7ou",
    "gen6doublesou",
    "gen4ou",
    "gen3ou",
    "gen1ou",
];

const P1: Observer = Observer::Side(SideId::P1);
const P2: Observer = Observer::Side(SideId::P2);
const SPECTATOR: Observer = Observer::Spectator;

/// A battle played to the end with the events `mode`: the state at every request, the trace's
/// events, the records.
fn play(format_id: &str, mode: EventMode) -> (Vec<BattleState>, Vec<TraceEvent>, Vec<EventRecord>) {
    let (rules, dex, start) = start_battle(format_id);
    let mut engine = BattleEngine::restore(rules, dex, start).expect("the battle's start");
    engine.set_event_mode(mode);
    let mut policy = Policy(3);
    let mut states = Vec::new();
    let mut records = Vec::new();
    while advance(&mut engine, &mut policy).is_some() {
        states.push(engine.state().clone());
        records.extend(engine.take_events());
        let choices = [
            policy.turn_choice(&engine, SideId::P1),
            policy.turn_choice(&engine, SideId::P2),
        ];
        engine
            .submit_turn_choices(choices)
            .expect("valid turn choices");
    }
    states.push(engine.state().clone());
    records.extend(engine.take_events());
    (states, engine.take_trace_events(), records)
}

#[test]
fn recording_the_events_changes_nothing_in_the_battle() {
    for format_id in FORMATS {
        let (states, trace, records) = play(format_id, EventMode::Off);
        assert!(records.is_empty(), "{format_id}: events recorded while off");
        let (states_on, trace_on, records_on) = play(format_id, EventMode::On);
        assert!(states == states_on, "{format_id}: the battle changed");
        assert!(trace == trace_on, "{format_id}: the trace changed");
        assert!(
            records_on.len() > 20,
            "{format_id}: {} events",
            records_on.len()
        );
    }
}

#[test]
fn every_observers_batch_reads_back_from_its_json() {
    for format_id in FORMATS {
        let (_, _, records) = play(format_id, EventMode::On);
        let batches = [
            EventBatch::omniscient(&records),
            EventBatch::seen_by(&records, P1),
            EventBatch::seen_by(&records, P2),
            EventBatch::seen_by(&records, SPECTATOR),
        ];
        for batch in batches {
            let read = EventBatch::from_json(&batch.to_json()).expect("the batch reads back");
            assert_eq!(read, batch, "{format_id}: {:?}", batch.observer());
            let pretty = EventBatch::from_json(&batch.to_json_pretty()).expect("indented too");
            assert_eq!(pretty, batch, "{format_id}");
        }
        // An observer's batch is the events it sees, numbered as the records are.
        let p2 = EventBatch::seen_by(&records, P2);
        let seen: Vec<_> = records
            .iter()
            .filter_map(|record| record.seen_by(P2).map(|event| (record.seq(), *event)))
            .collect();
        let batched: Vec<_> = p2.events().iter().map(|e| (e.seq, e.event)).collect();
        assert_eq!(batched, seen, "{format_id}");
    }
    // Not a batch, or one of another layout.
    let json = EventBatch::omniscient(&[]).to_json();
    assert_eq!(
        EventBatch::from_json(&json.replace("\"version\":1", "\"version\":9")),
        Err(EventBatchError::UnsupportedVersion {
            found: 9,
            supported: 1
        })
    );
    assert_eq!(
        EventBatch::from_json(&json.replace("-events", "-snapshot")),
        Err(EventBatchError::NotAnEventBatch)
    );
    assert!(matches!(
        EventBatch::from_json("{"),
        Err(EventBatchError::Json(_))
    ));
}

/// The engine's next request's choices from `policy`, submitted.
fn submit(engine: &mut BattleEngine, policy: &mut Policy) {
    let choices = [
        policy.turn_choice(engine, SideId::P1),
        policy.turn_choice(engine, SideId::P2),
    ];
    engine
        .submit_turn_choices(choices)
        .expect("valid turn choices");
}

#[test]
fn the_events_number_on_across_a_pause_a_snapshot_and_a_rewind() {
    let (rules, dex, start) = start_battle("gen9ou");
    let mut engine =
        BattleEngine::restore(rules.clone(), dex.clone(), start).expect("the battle's start");
    engine.set_event_mode(EventMode::On);
    let mut policy = Policy(5);
    let mut last = None;
    for _ in 0..3 {
        advance(&mut engine, &mut policy).expect("a turn's request");
        last = engine.take_events().last().map(EventRecord::seq).or(last);
        submit(&mut engine, &mut policy);
    }
    advance(&mut engine, &mut policy).expect("a turn's request");
    let taken = engine.take_events();
    let next = taken
        .last()
        .map(EventRecord::seq)
        .or(last)
        .expect("records")
        + 1;
    // Stopped and started again, the numbers go on.
    engine.set_event_mode(EventMode::Off);
    engine.set_event_mode(EventMode::On);
    let snapshot = engine.snapshot();
    let mut forked = engine.clone();
    submit(&mut forked, &mut policy);
    advance(&mut forked, &mut policy);
    let first = |records: Vec<EventRecord>| records.first().map(EventRecord::seq);
    assert_eq!(first(forked.take_events()), Some(next));
    // A snapshot carries them, through JSON too: the restored battle numbers on.
    let json = snapshot.to_json();
    let mut restored = BattleEngine::restore(
        rules,
        dex,
        pokemon_battle_engine::engine::BattleSnapshot::from_json(&json).expect("the snapshot"),
    )
    .expect("the restored battle");
    restored.set_event_mode(EventMode::On);
    submit(&mut restored, &mut policy);
    advance(&mut restored, &mut policy);
    assert_eq!(first(restored.take_events()), Some(next));
    // Rewound to it, the battle numbers its events from the snapshot's again.
    let mut rewound = forked;
    rewound.rewind(&snapshot).expect("the rewind");
    submit(&mut rewound, &mut policy);
    advance(&mut rewound, &mut policy);
    assert_eq!(first(rewound.take_events()), Some(next));
}

#[test]
fn records_follow_one_another_and_no_observer_sees_more_than_its_eye_may() {
    for format_id in FORMATS {
        let (states, _, records) = play(format_id, EventMode::On);
        let side = |pokemon: PokemonId| states[0].pokemon(pokemon).expect("a Pokémon").side;
        // The battle starts at turn 1's request, whose start came before.
        let mut turn = states[0].turn;
        for (index, record) in records.iter().enumerate() {
            assert_eq!(record.seq() as usize, index, "{format_id}: {record:?}");
            // Each turn starts once, the next after the last, and labels what follows.
            if let BattleEvent::TurnStarted { turn: started } = record.omniscient() {
                assert_eq!(*started, turn + 1, "{format_id}: {record:?}");
                turn = *started;
            }
            assert_eq!(record.turn(), turn, "{format_id}: {record:?}");
            // A Pokémon's HP: exact to its side, as the format shares it to the others (all
            // these formats' by percentage).
            if let BattleEvent::Damaged { pokemon, .. } | BattleEvent::Healed { pokemon, .. } =
                record.omniscient()
            {
                let own = Observer::Side(side(pokemon.pokemon));
                let foe = Observer::Side(side(pokemon.pokemon).other());
                for (eye, exact) in [(own, true), (foe, false), (SPECTATOR, false)] {
                    match record.seen_by(eye) {
                        Some(BattleEvent::Damaged { hp, .. } | BattleEvent::Healed { hp, .. }) => {
                            assert_eq!(
                                matches!(hp, Hp::Exact { .. }),
                                exact,
                                "{format_id}: {eye:?}: {record:?}"
                            )
                        }
                        // Regenerator's heal as its holder leaves, to its side alone.
                        None => assert!(!exact, "{format_id}: {eye:?}: {record:?}"),
                        other => panic!("{format_id}: {eye:?}: {other:?}"),
                    }
                }
            }
            let [p1, p2, spectator] = [P1, P2, SPECTATOR].map(|eye| record.seen_by(eye));
            // What a spectator sees, each player sees as much of.
            if spectator.is_some() {
                assert!(p1.is_some() && p2.is_some(), "{format_id}: {record:?}");
            }
            match spectator {
                Some(BattleEvent::PpChanged {
                    remaining: Some(_), ..
                }) => panic!("{format_id}: a spectator sees PP: {record:?}"),
                Some(BattleEvent::Transformed { moves, .. })
                    if moves.iter().any(Option::is_some) =>
                {
                    panic!("{format_id}: a spectator sees a Transform's moves: {record:?}")
                }
                _ => {}
            }
        }
    }
}

const ZOROARK: PokemonId = PokemonId(1);
const SNORLAX: PokemonId = PokemonId(2);
const FOE: PokemonId = PokemonId(3);

/// Zoroark (Illusion, Harden) and Snorlax, whom it shows itself as, against `foe`: Gen 9
/// singles, the events on from before the leads come in.
fn illusion_battle(foe: &[&str]) -> BattleEngine {
    let generation = Generation::Gen9;
    let rules = Arc::new(
        RulesResolver::resolve(&BattleSpec::new(generation, BattleMode::Singles, "custom"))
            .expect("the rules"),
    );
    let dex = Arc::new(DexResolver::resolve(generation));
    let set = |species: &str, moves: &[&str], ability: &str| {
        let mut set = PokemonSet::new(species, moves.iter().copied());
        set.ability = Some(ability.into());
        set.level = 50;
        set
    };
    let sets = [
        (ZOROARK, SideId::P1, set("Zoroark", &["Harden"], "Illusion")),
        (
            SNORLAX,
            SideId::P1,
            set("Snorlax", &["Harden"], "Thick Fat"),
        ),
        (FOE, SideId::P2, set("Blissey", foe, "Natural Cure")),
    ];
    let pokemon = sets
        .iter()
        .map(|(id, side, set)| build_pokemon(&dex, *id, *side, set).expect("a set"))
        .collect();
    let mut p1 = SideState::new(vec![ZOROARK, SNORLAX], 1);
    p1.active[0] = Some(ZOROARK);
    let mut p2 = SideState::new(vec![FOE], 1);
    p2.active[0] = Some(FOE);
    let state = BattleState::new(pokemon, [p1, p2], 1);
    let mut engine = BattleEngine::try_new(rules, dex, state).expect("the battle");
    engine.set_event_mode(EventMode::On);
    engine.run_lead_switch_ins();
    engine
}

/// Each side uses its first move on the other; the turn's records.
fn turn(engine: &mut BattleEngine) -> Vec<EventRecord> {
    engine.take_events();
    let choice = |side: SideId, actor: PokemonId| SideChoice {
        side,
        actions: vec![SlotChoice {
            actor,
            action: ActionChoice::Move {
                slot: MoveSlot::new(0).expect("a slot"),
                target: Some(DeclaredTarget(
                    engine
                        .rules()
                        .topology()
                        .position(side.other(), 0)
                        .expect("the foe's position"),
                )),
                mechanic: None,
            },
        }],
    };
    let choices = [choice(SideId::P1, ZOROARK), choice(SideId::P2, FOE)]
        .map(|choice| choices::named_only(engine, choice));
    engine.submit_turn_choices(choices).expect("the choices");
    while let EngineStep::Progressed { .. } = engine.step().expect("a step") {}
    engine.take_events()
}

#[test]
fn the_leads_come_in_before_the_first_turn_starts_an_illusion_in_its_disguise() {
    let mut engine = illusion_battle(&["Harden"]);
    // The teams aside (`each_side_knows_its_own_team_from_the_start_and_at_every_request`).
    let records: Vec<EventRecord> = engine
        .take_events()
        .into_iter()
        .filter(|record| {
            !matches!(
                record.omniscient(),
                BattleEvent::TeamSize { .. } | BattleEvent::MemberState { .. }
            )
        })
        .collect();
    let kinds: Vec<_> = records.iter().map(EventRecord::omniscient).collect();
    let [
        BattleEvent::SwitchedIn {
            pokemon:
                PokemonAt {
                    pokemon: ZOROARK,
                    at: own_at,
                },
            kind: SwitchKind::Lead,
            details: own,
            ..
        },
        BattleEvent::SwitchedIn {
            pokemon: PokemonAt { pokemon: FOE, .. },
            ..
        },
        BattleEvent::TurnStarted { turn: 1 },
    ] = kinds[..]
    else {
        panic!("{kinds:#?}");
    };
    assert!(records[..2].iter().all(|record| record.turn() == 0));
    assert_eq!(
        *own_at,
        engine.rules().topology().position(SideId::P1, 0),
        "a lead comes in at its position"
    );
    let zoroark = engine.state().pokemon(ZOROARK).expect("Zoroark");
    let snorlax = engine.state().pokemon(SNORLAX).expect("Snorlax");
    assert_eq!(own.species, zoroark.species);
    for eye in [P2, SPECTATOR] {
        let Some(BattleEvent::SwitchedIn {
            pokemon, details, ..
        }) = records[0].seen_by(eye)
        else {
            panic!("{eye:?}: {:?}", records[0]);
        };
        // The disguise's species and gender, Zoroark's own level and HP.
        assert_eq!(pokemon.pokemon, SNORLAX);
        assert_eq!(pokemon.at, *own_at);
        assert_eq!(details.species, snorlax.species);
        assert_eq!(details.gender, snorlax.gender);
        assert_eq!(details.level, zoroark.level);
        assert_eq!(details.hp, own.hp);
    }
}

#[test]
fn an_illusion_shows_its_disguise_to_the_ones_it_fools() {
    let mut engine = illusion_battle(&["Harden"]);
    let records = turn(&mut engine);
    let boost = records
        .iter()
        .find(|record| {
            matches!(
                record.omniscient(),
                BattleEvent::StatStageChanged {
                    stat: Stat::Defense,
                    pokemon: PokemonAt {
                        pokemon: ZOROARK,
                        ..
                    },
                    ..
                }
            )
        })
        .expect("Zoroark's Harden");
    let pokemon = |eye| match boost.seen_by(eye) {
        Some(BattleEvent::StatStageChanged { pokemon, stage, .. }) => (*pokemon, *stage),
        other => panic!("{other:?}"),
    };
    // The disguise's id to the ones it fools, where the holder stands to every eye.
    let at = engine
        .rules()
        .topology()
        .position(SideId::P1, 0)
        .expect("P1's position");
    let named = |pokemon| PokemonAt {
        pokemon,
        at: Some(at),
    };
    assert_eq!(pokemon(P1), (named(ZOROARK), 1));
    assert_eq!(pokemon(P2), (named(SNORLAX), 1));
    assert_eq!(pokemon(SPECTATOR), (named(SNORLAX), 1));
    let used = records
        .iter()
        .find(|record| {
            matches!(
                record.omniscient(),
                BattleEvent::MoveUsed {
                    user: PokemonAt {
                        pokemon: ZOROARK,
                        ..
                    },
                    ..
                }
            )
        })
        .expect("Zoroark's move");
    assert!(matches!(
        used.seen_by(SPECTATOR),
        Some(BattleEvent::MoveUsed {
            user: PokemonAt {
                pokemon: SNORLAX,
                ..
            },
            ..
        })
    ));
}

#[test]
fn a_volatile_no_line_shows_and_a_pp_count_are_the_holders_sides_alone() {
    let mut engine = illusion_battle(&["Protect"]);
    let records = turn(&mut engine);
    let started = |kind| {
        records
            .iter()
            .find(|record| {
                matches!(record.omniscient(),
                    BattleEvent::VolatileStarted { pokemon: PokemonAt { pokemon: FOE, .. }, kind: started, .. } if *started == kind)
            })
            .unwrap_or_else(|| panic!("{kind:?} started: {records:#?}"))
    };
    let protect = started(VolatileConditionKind::Protect);
    for (eye, lasts) in [
        (P2, Lasts::UntilEnded),
        (P1, Lasts::ForTheTurn),
        (SPECTATOR, Lasts::ForTheTurn),
    ] {
        assert!(
            matches!(protect.seen_by(eye), Some(BattleEvent::VolatileStarted { lasts: seen, .. }) if *seen == lasts),
            "{eye:?}: {protect:?}"
        );
    }
    let stall = started(VolatileConditionKind::Stall);
    assert!(stall.seen_by(P2).is_some());
    assert_eq!(stall.seen_by(P1), None);
    assert_eq!(stall.seen_by(SPECTATOR), None);
    let pp = records
        .iter()
        .find(|record| {
            matches!(
                record.omniscient(),
                BattleEvent::PpChanged {
                    pokemon: PokemonAt { pokemon: FOE, .. },
                    ..
                }
            )
        })
        .expect("Protect's PP");
    assert!(matches!(
        pp.seen_by(P2),
        Some(BattleEvent::PpChanged {
            remaining: Some(_),
            ..
        })
    ));
    assert_eq!(pp.seen_by(P1), None);
}

/// The members of `eye`'s side whose states `records` gave it, in order.
fn members_given(records: &[EventRecord], eye: Observer) -> Vec<PokemonId> {
    records
        .iter()
        .filter_map(|record| match record.seen_by(eye) {
            Some(BattleEvent::MemberState { member, .. }) => Some(member.pokemon),
            _ => None,
        })
        .collect()
}

#[test]
fn each_side_knows_its_own_team_from_the_start_and_at_every_request() {
    let mut engine = illusion_battle(&["Harden"]);
    let records = engine.take_events();
    // The sizes first, to everyone.
    let sizes: Vec<_> = records
        .iter()
        .filter_map(|record| match *record.omniscient() {
            BattleEvent::TeamSize { side, size } => {
                assert!(
                    [P1, P2, SPECTATOR]
                        .iter()
                        .all(|eye| record.seen_by(*eye).is_some()),
                    "{record:?}"
                );
                Some((side, size))
            }
            _ => None,
        })
        .collect();
    assert_eq!(sizes, [(SideId::P1, 2), (SideId::P2, 1)]);
    // Each side's members as the battle starts and at the first request, to it alone: Zoroark
    // as itself to its own side.
    assert_eq!(
        members_given(&records, P1),
        [ZOROARK, SNORLAX, ZOROARK, SNORLAX]
    );
    assert_eq!(members_given(&records, P2), [FOE, FOE]);
    assert!(members_given(&records, SPECTATOR).is_empty());
    let zoroark = engine.state().pokemon(ZOROARK).expect("Zoroark");
    let own = records
        .iter()
        .rev()
        .find_map(|record| match record.seen_by(P1) {
            Some(BattleEvent::MemberState { member, .. }) if member.pokemon == ZOROARK => {
                Some(*member)
            }
            _ => None,
        })
        .expect("Zoroark's state");
    assert_eq!(own.details.species, zoroark.species);
    assert_eq!(own.at, engine.rules().topology().position(SideId::P1, 0));
    assert_eq!(own.moves[0], Some((MoveId::HARDEN, 48, 48)));
    // A turn's request: the states again, with the PP its Harden spent; control going back with
    // nothing new gives none.
    let records = turn(&mut engine);
    assert_eq!(members_given(&records, P1), [ZOROARK, SNORLAX]);
    let spent = records.iter().find_map(|record| match record.seen_by(P1) {
        Some(BattleEvent::MemberState { member, .. }) if member.pokemon == ZOROARK => {
            Some(member.moves[0])
        }
        _ => None,
    });
    assert_eq!(spent, Some(Some((MoveId::HARDEN, 47, 48))));
    assert!(engine.take_events().is_empty());
}
