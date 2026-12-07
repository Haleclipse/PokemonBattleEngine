//! The comparison at a checkpoint: the lines and the records tallied kind by kind and Pokémon by
//! Pokémon, as the generation's era words them.

use std::collections::{BTreeMap, BTreeSet};

use pokemon_battle_engine::dex::ResolvedDex;
use pokemon_battle_engine::events::{
    BattleEvent, BlockReason, CantReason, Cause, Effectiveness, EventRecord, FailReason, TurnOrder,
};
use pokemon_battle_engine::ids::{AbilityId, ItemId, MoveId, PokemonId};
use pokemon_battle_engine::spec::Generation;
use pokemon_battle_engine::state::{
    FieldConditionKind, SideConditionKind, TerrainKind, VolatileConditionKind,
};
use serde_json::Value;

use crate::support::scenario::messages::kinds::{
    ACTIVATED_ABILITIES, IMMUNE_ABILITIES, INSTRUCT, showdown_kind, veil_kind,
};
use crate::support::scenario::model::{Compiled, Who};
use crate::support::scenario::plan::ReplayReport;

/// How many of each message a checkpoint has: by kind, the Pokémon it names (a miss its user,
/// an `-activate` its holder, a hit message its target; `-combine` none) and a hit count's
/// number.
type Tally = BTreeMap<(&'static str, Option<PokemonId>, u8), usize>;

/// The battle's generation, and the dex that names its abilities.
struct Era<'a> {
    pub(super) generation: Generation,
    pub(super) dex: &'a ResolvedDex,
}

impl Era<'_> {
    /// An ability's `-activate` key, as `ACTIVATED_ABILITIES` has it: Synchronize's is written
    /// from Gen 5 (Gen 3-4's `-status … [from]` names it), Oblivious's from Gen 6 (Gen 3-5 write
    /// only the `-end … [from]`).
    fn activated_ability(&self, ability: AbilityId) -> Option<&'static str> {
        let name = &self.dex.ability_by_id(ability)?.name;
        let key = ACTIVATED_ABILITIES
            .into_iter()
            .find(|key| key.strip_prefix("ability: ") == Some(name.as_str()))?;
        let from = match ability {
            AbilityId::SYNCHRONIZE => Generation::Gen5,
            AbilityId::OBLIVIOUS => Generation::Gen6,
            _ => Generation::Gen1,
        };
        (self.generation >= from).then_some(key)
    }

    /// An ability's `-immune` key, as `IMMUNE_ABILITIES` has it.
    fn immune_ability(&self, ability: AbilityId) -> Option<&'static str> {
        let name = &self.dex.ability_by_id(ability)?.name;
        IMMUNE_ABILITIES
            .into_iter()
            .find(|key| key.strip_prefix("immune: ") == Some(name.as_str()))
    }
}

pub(in crate::support::scenario) fn compare_messages(
    report: &mut ReplayReport,
    checkpoint: &str,
    compiled: &mut Compiled,
    oracle_frame: &Value,
) {
    let mut ours = Tally::new();
    // `MESSAGES_DEBUG=1`: each checkpoint's events, both engines'. `MESSAGES_KIND=k`: where kind
    // `k` differs, the events that made it on each side (with the move line before Showdown's).
    let debug = std::env::var_os("MESSAGES_DEBUG").is_some();
    let kind_debug = std::env::var("MESSAGES_KIND").ok();
    let mut ours_by_kind: Vec<String> = Vec::new();
    let mut theirs_by_kind: Vec<String> = Vec::new();
    let seen = {
        let records: Vec<&EventRecord> = compiled
            .events
            .iter()
            .map(|(_, record)| record)
            .chain(compiled.engine.events())
            .collect();
        let era = Era {
            generation: compiled.rules.generation(),
            dex: &compiled.dex,
        };
        let from = compiled.messages_compared.min(records.len());
        for record in &records[from..] {
            tally(&mut ours, record.omniscient(), &era);
            if let Some(kind) = &kind_debug {
                let mut one = Tally::new();
                tally(&mut one, record.omniscient(), &era);
                if one.keys().any(|(k, ..)| k == kind) {
                    ours_by_kind.push(format!("{:?}", record.omniscient()));
                }
            }
            if debug {
                eprintln!("{checkpoint} rust: {:?}", record.omniscient());
            }
        }
        records.len()
    };
    compiled.messages_compared = seen;
    let mut theirs = Tally::new();
    let events = oracle_frame["events"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let generation = compiled.rules.generation();
    let mut previous: Option<&Value> = None;
    let mut last_move: Option<&Value> = None;
    // Whether the action under way started its user's Bide (`-start|p|move: Bide`).
    let mut bide_started = false;
    for event in events {
        if event["kind"] == "move" {
            last_move = Some(event);
            bide_started = false;
        }
        if event["kind"] == "start" && event["args"][1] == "move: Bide" {
            bide_started = true;
        }
        if debug {
            eprintln!("{checkpoint} showdown: {event}");
        }
        // Collision Course's and Electro Drift's `onBasePower` run `runEffectiveness` once more:
        // Tera Shell's line comes twice for one hit, said once.
        let repeated = previous == Some(event);
        previous = Some(event);
        if repeated && event["args"][1].as_str() == Some("ability: Tera Shell") {
            continue;
        }
        let Some((kind, who)) = showdown_kind(event) else {
            continue;
        };
        // Gen 2's Splash: the cartridge says "But nothing happened!" alone (pokecrystal
        // `BattleCommand_Splash`); Showdown's gen2 `moveHit` adds a `-fail` (issues.md I243).
        if generation == Generation::Gen2
            && kind == "fail"
            && last_move.is_some_and(|line| line["move"] == "Splash")
        {
            continue;
        }
        // Bide's first turn under Parental Bond (Gen 6-7): the cartridge stores energy and says
        // so (`-start`), the two strikes being the release's; Showdown runs the start as two
        // hits, the second adding the volatile again, and says the move did nothing (`-fail`)
        // after one hit (`-hitcount|p|1`, issues.md I244).
        if matches!(kind, "fail" | "hitcount")
            && bide_started
            && last_move
                .is_some_and(|line| line["move"] == "Bide" && line["user"] == event["pokemon"])
        {
            continue;
        }
        // Gen 2's Sketch in a link battle says "But nothing happened!" before any Substitute
        // check (pokecrystal `BattleCommand_Sketch`); Showdown's gen2 Substitute stops it by name
        // (`[block] Sketch`, issues.md I243).
        if kind == "substitute block" && event["args"][2] == "[block] Sketch" {
            continue;
        }
        if kind_debug.as_deref() == Some(kind) {
            theirs_by_kind.push(format!(
                "{} after {}",
                event,
                last_move.map_or(String::new(), |m| m.to_string())
            ));
        }
        let pokemon = match who {
            Some(who) => match named(compiled, &who) {
                Some(pokemon) => Some(pokemon),
                None => {
                    report
                        .divergences
                        .push(format!("{checkpoint}: messages: no Pokémon for {event}"));
                    continue;
                }
            },
            None => None,
        };
        // A hit count's number; Perish Song's count, off `perishN`; Magnitude's magnitude.
        let count = match kind {
            "move: Magnitude" => event["args"][2]
                .as_str()
                .and_then(|magnitude| magnitude.parse().ok()),
            "perish" => event["args"][1]
                .as_str()
                .and_then(|effect| effect.strip_prefix("perish"))
                .and_then(|count| count.parse().ok()),
            _ => event["count"]
                .as_u64()
                .and_then(|count| u8::try_from(count).ok()),
        }
        .unwrap_or(0);
        *theirs.entry((kind, pokemon, count)).or_default() += 1;
    }
    if let Some(kind) = &kind_debug
        && ours
            .iter()
            .filter(|((k, ..), _)| k == kind)
            .map(|(key, n)| (key, *n))
            .collect::<Vec<_>>()
            != theirs
                .iter()
                .filter(|((k, ..), _)| k == kind)
                .map(|(key, n)| (key, *n))
                .collect::<Vec<_>>()
    {
        for line in &ours_by_kind {
            eprintln!(
                "KIND rust {checkpoint} {:?} {line}",
                compiled.rules.generation()
            );
        }
        for line in &theirs_by_kind {
            eprintln!(
                "KIND showdown {checkpoint} {:?} {line}",
                compiled.rules.generation()
            );
        }
    }
    let keys: BTreeSet<_> = ours.keys().chain(theirs.keys()).copied().collect();
    for key in keys {
        let (rust, showdown) = (
            ours.get(&key).copied().unwrap_or(0),
            theirs.get(&key).copied().unwrap_or(0),
        );
        if rust != showdown {
            let (kind, pokemon, count) = key;
            report.divergences.push(format!(
                "{checkpoint}: messages: {kind} {pokemon:?}{} rust={rust} showdown={showdown}",
                if matches!(kind, "hitcount" | "perish" | "move: Magnitude") {
                    format!(" ×{count}")
                } else {
                    String::new()
                }
            ));
        }
    }
}

/// Adds what `event` says to `tally`.
fn tally(tally: &mut Tally, event: &BattleEvent, era: &Era<'_>) {
    let generation = era.generation;
    let mut add = |kind: &'static str, pokemon: Option<PokemonId>, count: u8| {
        *tally.entry((kind, pokemon, count)).or_default() += 1;
    };
    match *event {
        BattleEvent::Missed { user, .. } => add("miss", Some(user.pokemon), 0),
        BattleEvent::HitResult {
            target,
            critical,
            effectiveness,
        } => {
            match effectiveness {
                Effectiveness::Super => add("supereffective", Some(target.pokemon), 0),
                Effectiveness::Resisted => add("resisted", Some(target.pokemon), 0),
                _ => {}
            }
            if critical {
                add("crit", Some(target.pokemon), 0);
            }
        }
        BattleEvent::HitCount { target, hits } => add("hitcount", Some(target.pokemon), hits),
        BattleEvent::MoveSnatched { pokemon, .. } => add("move: Snatch", Some(pokemon.pokemon), 0),
        BattleEvent::SubstituteHit {
            pokemon,
            broken: false,
        } => add("substitute", Some(pokemon.pokemon), 0),
        BattleEvent::OneHitKo { .. } => add("ohko", None, 0),
        BattleEvent::FieldConditionActivated {
            pokemon,
            kind: FieldConditionKind::Gravity,
        } => add("gravity", Some(pokemon.pokemon), 0),
        BattleEvent::PerishCount { pokemon, count } => add("perish", Some(pokemon.pokemon), count),
        BattleEvent::VolatileActivated { pokemon, kind } => match kind {
            VolatileConditionKind::Confusion => add("confusion", Some(pokemon.pokemon), 0),
            VolatileConditionKind::Attract => add("attract", Some(pokemon.pokemon), 0),
            VolatileConditionKind::Bide => add("bide", Some(pokemon.pokemon), 0),
            VolatileConditionKind::Pursuit => add("move: Pursuit", Some(pokemon.pokemon), 0),
            VolatileConditionKind::DestinyBond => {
                add("move: Destiny Bond", Some(pokemon.pokemon), 0);
            }
            VolatileConditionKind::Rage => add("move: Rage", Some(pokemon.pokemon), 0),
            _ => {}
        },
        BattleEvent::VolatileStarted { pokemon, kind, .. } => match kind {
            VolatileConditionKind::Trapped => add("trapped", Some(pokemon.pokemon), 0),
            // Gen 1's binding says nothing as it starts (Showdown's gen1 mod; `cant` follows).
            VolatileConditionKind::PartiallyTrapped if generation != Generation::Gen1 => {
                add("partial trap", Some(pokemon.pokemon), 0);
            }
            // Counted, not named: Gen 2's lock is the target's flag, the line its user's.
            VolatileConditionKind::LockOn | VolatileConditionKind::LockedOn => {
                add("lock-on", None, 0);
            }
            _ => {}
        },
        // Heal Block refusing Pollen Puff's heal of an ally: Showdown names the user, as if it
        // could not move (`cant|user|move: Heal Block|Pollen Puff`, its own FIXME).
        BattleEvent::MoveBlocked {
            user,
            reason: BlockReason::HealBlock,
            ..
        } => add("cant Heal Block", Some(user.pokemon), 0),
        BattleEvent::MoveBlocked {
            user,
            target,
            reason,
            ..
        } => {
            let kind = match reason {
                BlockReason::Protected => "protect",
                BlockReason::Substitute if generation == Generation::Gen2 => "substitute block",
                BlockReason::WideGuard => "move: Wide Guard",
                BlockReason::QuickGuard => "move: Quick Guard",
                BlockReason::MatBlock => "move: Mat Block",
                BlockReason::CraftyShield => "move: Crafty Shield",
                BlockReason::PsychicTerrain => "move: Psychic Terrain",
                BlockReason::Item(ItemId::SAFETY_GOGGLES) => "item: Safety Goggles",
                BlockReason::Item(ItemId::ABILITY_SHIELD) => "block: Ability Shield",
                BlockReason::Ability(AbilityId::TELEPATHY) => "ability: Telepathy",
                BlockReason::Ability(ability) => match era.immune_ability(ability) {
                    Some(kind) => kind,
                    None => return,
                },
                BlockReason::Ohko => "immune ohko",
                BlockReason::Immune | BlockReason::Powder => "immune",
                // The move's own TryHit (Gen 3+ `-fail|user`, Gen 1-2 `-fail|target`), a status
                // move on a Substitute (Gen 3+ `-fail|user`; Gen 1's `-fail|target`).
                BlockReason::Other | BlockReason::Substitute => {
                    let named = if generation <= Generation::Gen2 {
                        target
                    } else {
                        user
                    };
                    add("fail", Some(named.pokemon), 0);
                    return;
                }
                _ => return,
            };
            add(kind, Some(target.pokemon), 0);
        }
        BattleEvent::CantMove {
            pokemon, reason, ..
        } => {
            let kind = match reason {
                CantReason::Sleep => "cant slp",
                CantReason::Freeze => "cant frz",
                CantReason::Paralysis => "cant par",
                CantReason::Flinch => "cant flinch",
                CantReason::Recharge => "cant recharge",
                CantReason::Disabled => "cant Disable",
                CantReason::Gravity => "cant Gravity",
                CantReason::Taunt => "cant Taunt",
                CantReason::Imprison => "cant Imprison",
                CantReason::HealBlock => "cant Heal Block",
                CantReason::ThroatChop => "cant Throat Chop",
                CantReason::Attract => "cant Attract",
                CantReason::PartiallyTrapped => "cant partiallytrapped",
                CantReason::LostFocus => "cant Focus Punch",
                CantReason::Truant => "cant Truant",
                CantReason::NoPp => "cant nopp",
                _ => return,
            };
            add(kind, Some(pokemon.pokemon), 0);
        }
        BattleEvent::MoveCharging { user, .. } => add("prepare", Some(user.pokemon), 0),
        BattleEvent::DragBlocked {
            pokemon,
            cause: Some(cause),
        } => {
            let kind = match cause {
                Cause::Volatile(VolatileConditionKind::Ingrain) => "move: Ingrain",
                Cause::Ability {
                    ability: AbilityId::SUCTION_CUPS,
                    ..
                } => "ability: Suction Cups",
                Cause::Ability {
                    ability: AbilityId::GUARD_DOG,
                    ..
                } => "ability: Guard Dog",
                Cause::Volatile(VolatileConditionKind::Dynamax) => "block: Dynamax",
                _ => return,
            };
            add(kind, Some(pokemon.pokemon), 0);
        }
        BattleEvent::SideConditionsSwapped => add("move: Court Change", None, 0),
        // Gen 2's Heal Bell and Gen 3-4's Aromatherapy write `-cureteam`, Gen 2+'s Haze
        // `-clearallboost`: not compared there.
        BattleEvent::MoveActivated {
            pokemon, move_id, ..
        } => {
            let kind = match move_id {
                MoveId::BEAT_UP => "move: Beat Up",
                MoveId::TRICK | MoveId::SWITCHEROO => "move: Trick",
                MoveId::HEAL_BELL if generation >= Generation::Gen3 => "move: Heal Bell",
                MoveId::AROMATHERAPY if generation >= Generation::Gen5 => "move: Aromatherapy",
                MoveId::HAZE if generation == Generation::Gen1 => "move: Haze",
                MoveId::POWER_SPLIT => "move: Power Split",
                MoveId::GUARD_SPLIT => "move: Guard Split",
                MoveId::SPEED_SWAP => "move: Speed Swap",
                MoveId::TIDY_UP => "move: Tidy Up",
                MoveId::FICKLE_BEAM => "move: Fickle Beam",
                _ => return,
            };
            add(kind, Some(pokemon.pokemon), 0);
        }
        BattleEvent::ProtectionLifted { pokemon, .. } => add("broken", Some(pokemon.pokemon), 0),
        BattleEvent::ItemShown {
            pokemon,
            cause:
                Some(Cause::Move {
                    move_id: MoveId::POLTERGEIST,
                    ..
                }),
            ..
        } => add("move: Poltergeist", Some(pokemon.pokemon), 0),
        BattleEvent::MagnitudeDrawn { pokemon, magnitude } => {
            add("move: Magnitude", Some(pokemon.pokemon), magnitude);
        }
        BattleEvent::SideConditionActivated { pokemon, kind } => {
            let kind = match kind {
                SideConditionKind::StickyWeb => "move: Sticky Web",
                SideConditionKind::Safeguard => "move: Safeguard",
                _ => return,
            };
            add(kind, Some(pokemon.pokemon), 0);
        }
        BattleEvent::StatusBlocked {
            pokemon,
            cause: Some(Cause::SideCondition(SideConditionKind::Safeguard)),
            ..
        } => add("move: Safeguard", Some(pokemon.pokemon), 0),
        BattleEvent::StatusBlocked {
            pokemon,
            cause: None,
            ..
        } => add("immune", Some(pokemon.pokemon), 0),
        // Flower Veil's for its side's Grass types (`-block|p|ability: Flower Veil|[of] holder`).
        BattleEvent::StatChangeBlocked {
            pokemon,
            cause:
                Some(Cause::Ability {
                    ability: AbilityId::FLOWER_VEIL,
                    ..
                }),
            ..
        } => add("block: Flower Veil", Some(pokemon.pokemon), 0),
        // A volatile refused (R-M11-297): Own Tempo's confusion (`-immune|p|confusion|[from]
        // ability: Own Tempo`), a veil's, the target's own ability's.
        BattleEvent::VolatileBlocked {
            pokemon,
            kind,
            cause:
                Some(Cause::Ability {
                    pokemon: holder,
                    ability,
                }),
        } => {
            let key = if ability == AbilityId::OWN_TEMPO && kind == VolatileConditionKind::Confusion
            {
                Some("immune confusion")
            } else if let Some(veil) = veil_kind(ability) {
                Some(veil)
            } else if holder.pokemon == pokemon.pokemon {
                era.immune_ability(ability)
            } else {
                None
            };
            if let Some(key) = key {
                add(key, Some(pokemon.pokemon), 0);
            }
        }
        // An ability or item keeping a drop off (`-fail|p|unboost|[from] …`), once for a
        // `boost()`; Mirror Armor's is its `-ability` line.
        BattleEvent::StatChangeBlocked {
            pokemon,
            cause: Some(Cause::Ability { ability, .. }),
            ..
        } if !matches!(ability, AbilityId::MIRROR_ARMOR | AbilityId::FLOWER_VEIL) => {
            add("unboost", Some(pokemon.pokemon), 0);
        }
        BattleEvent::StatChangeBlocked {
            pokemon,
            cause: Some(Cause::Item { .. }),
            ..
        } => add("unboost", Some(pokemon.pokemon), 0),
        // An ability's drop a Substitute keeps out (Intimidate, Supersweet Syrup).
        BattleEvent::StatChangeBlocked {
            pokemon,
            cause: Some(Cause::Volatile(VolatileConditionKind::Substitute)),
            ..
        } => add("immune", Some(pokemon.pokemon), 0),
        BattleEvent::StatusBlocked {
            pokemon,
            cause: Some(Cause::Status(_)),
            ..
        } => add("fail status", Some(pokemon.pokemon), 0),
        BattleEvent::StatusBlocked {
            pokemon,
            cause: Some(Cause::Volatile(VolatileConditionKind::Uproar)),
            ..
        } => add("fail uproar", Some(pokemon.pokemon), 0),
        // The target's own ability (`-immune|p|[from] ability: X`); Pastel Veil's, its holder's
        // too, is the ally's handler's (`-block|p|ability: Pastel Veil|[of] holder`).
        BattleEvent::StatusBlocked {
            pokemon,
            cause:
                Some(Cause::Ability {
                    pokemon: holder,
                    ability,
                }),
            ..
        } => {
            // Synchronize's status refused by another held: `-fail|holder`.
            if ability == AbilityId::SYNCHRONIZE && holder.pokemon != pokemon.pokemon {
                add("fail", Some(holder.pokemon), 0);
                return;
            }
            let kind = if let Some(veil) = veil_kind(ability) {
                Some(veil)
            } else if holder.pokemon == pokemon.pokemon {
                era.immune_ability(ability)
            } else {
                None
            };
            if let Some(kind) = kind {
                add(kind, Some(pokemon.pokemon), 0);
            }
        }
        BattleEvent::StatusBlocked {
            pokemon,
            cause: Some(Cause::Terrain(terrain)),
            ..
        }
        | BattleEvent::TerrainActivated { pokemon, terrain } => {
            let kind = match terrain {
                TerrainKind::Misty => "move: Misty Terrain",
                TerrainKind::Electric => "move: Electric Terrain",
                _ => return,
            };
            add(kind, Some(pokemon.pokemon), 0);
        }
        BattleEvent::StatChangeBlocked {
            pokemon,
            cause:
                Some(
                    Cause::SideCondition(SideConditionKind::Mist)
                    | Cause::Volatile(VolatileConditionKind::Mist),
                ),
            ..
        } => add("move: Mist", Some(pokemon.pokemon), 0),
        BattleEvent::MoveFailed {
            user,
            move_id,
            reason,
            on,
        } => {
            let (kind, pokemon) = match reason {
                FailReason::Powder => ("move: Powder", Some(user.pokemon)),
                // Unsprung, Shell Trap's `cant|user|Shell Trap|Shell Trap`.
                FailReason::Failed if move_id == MoveId::SHELL_TRAP => {
                    ("cant Shell Trap", Some(user.pokemon))
                }
                FailReason::Ability {
                    holder,
                    ability:
                        AbilityId::DAMP
                        | AbilityId::DAZZLING
                        | AbilityId::QUEENLY_MAJESTY
                        | AbilityId::ARMOR_TAIL,
                } => ("cant ability", Some(holder.pokemon)),
                // The user's own refusing Rest (`-fail|user|[from] ability: Insomnia|[of] user`).
                FailReason::Ability {
                    ability: AbilityId::INSOMNIA | AbilityId::VITAL_SPIRIT,
                    ..
                } => ("fail", Some(user.pokemon)),
                FailReason::Weather(_) => ("fail weather", Some(user.pokemon)),
                // Gen 1-4's `-notarget` (Gen 1's naming no one); Gen 5+ write `-fail`.
                FailReason::NoTarget if generation == Generation::Gen1 => ("notarget", None),
                FailReason::NoTarget if generation <= Generation::Gen4 => {
                    ("notarget", Some(user.pokemon))
                }
                // R-M11-294: a bare `-fail`, naming whom the event says (`on`).
                FailReason::NoTarget | FailReason::Failed => ("fail", Some(on.pokemon)),
                FailReason::FullHp => ("fail heal", Some(on.pokemon)),
                _ => return,
            };
            add(kind, pokemon, 0);
        }
        BattleEvent::AbilityShown { pokemon, ability } => {
            if ability == AbilityId::DANCER {
                add("ability: Dancer", Some(pokemon.pokemon), 0);
            } else if let Some(kind) = era.activated_ability(ability) {
                add(kind, Some(pokemon.pokemon), 0);
            }
        }
        // Gen 7-8's Battle Bond is the forme change (Gen 9's shows the ability).
        BattleEvent::FormeChanged {
            pokemon,
            cause:
                Some(Cause::Ability {
                    ability: AbilityId::BATTLE_BOND,
                    ..
                }),
            ..
        } if matches!(generation, Generation::Gen7 | Generation::Gen8) => {
            add("ability: Battle Bond", Some(pokemon.pokemon), 0);
        }
        BattleEvent::TypesChanged {
            pokemon,
            cause:
                Some(Cause::Ability {
                    ability: AbilityId::MIMICRY,
                    ..
                }),
            ..
        } => add("ability: Mimicry", Some(pokemon.pokemon), 0),
        BattleEvent::AbilitiesSwapped { source, .. } => add("skill swap", Some(source.pokemon), 0),
        BattleEvent::MoveCopied {
            pokemon,
            by: MoveId::MIMIC,
            ..
        } => add("mimic", Some(pokemon.pokemon), 0),
        // Gen 2-4's Sketch writes Mimic's line (Showdown's gen4 mod).
        BattleEvent::MoveCopied {
            pokemon,
            by: MoveId::SKETCH,
            ..
        } => add(
            if matches!(
                generation,
                Generation::Gen2 | Generation::Gen3 | Generation::Gen4
            ) {
                "mimic"
            } else {
                "sketch"
            },
            Some(pokemon.pokemon),
            0,
        ),
        BattleEvent::ItemActivated { pokemon, item } => {
            let kind = match item {
                ItemId::QUICK_CLAW => "item: Quick Claw",
                // `-block|holder|item: Ability Shield`.
                ItemId::ABILITY_SHIELD => "block: Ability Shield",
                ItemId::PROTECTIVE_PADS => "item: Protective Pads",
                // Gen 4's is a `-message` naming no one.
                ItemId::CUSTAP_BERRY if generation >= Generation::Gen5 => "item: Custap Berry",
                _ => return,
            };
            add(kind, Some(pokemon.pokemon), 0);
        }
        BattleEvent::PpChanged {
            pokemon,
            cause: Some(cause),
            ..
        } => {
            let kind = match cause {
                Cause::Move {
                    move_id: MoveId::SPITE,
                    ..
                } => "spite",
                Cause::Move {
                    move_id: MoveId::EERIE_SPELL,
                    ..
                } => "move: Eerie Spell",
                Cause::Volatile(VolatileConditionKind::Grudge) => "move: Grudge",
                Cause::Item {
                    item: ItemId::LEPPA_BERRY,
                    ..
                } => "item: Leppa Berry",
                Cause::Item {
                    item: ItemId::MYSTERY_BERRY,
                    ..
                } => "item: Mystery Berry",
                _ => return,
            };
            add(kind, Some(pokemon.pokemon), 0);
        }
        BattleEvent::Endured {
            pokemon,
            cause: Some(cause),
        } => {
            let kind = match cause {
                Cause::Move {
                    move_id: MoveId::ENDURE,
                    ..
                } => "move: Endure",
                Cause::Item {
                    item: ItemId::FOCUS_BAND,
                    ..
                } => "item: Focus Band",
                Cause::Ability {
                    ability: AbilityId::STURDY,
                    ..
                } => "ability: Sturdy",
                _ => return,
            };
            add(kind, Some(pokemon.pokemon), 0);
        }
        BattleEvent::OrderChanged { pokemon, to } => {
            let kind = match to {
                TurnOrder::Next => "move: After You",
                _ => "move: Quash",
            };
            add(kind, Some(pokemon.pokemon), 0);
        }
        BattleEvent::MoveRedirected {
            to,
            cause: Some(Cause::Ability { ability, .. }),
            ..
        } if matches!(ability, AbilityId::LIGHTNING_ROD | AbilityId::STORM_DRAIN) => {
            let kind = if ability == AbilityId::LIGHTNING_ROD {
                "ability: Lightning Rod"
            } else {
                "ability: Storm Drain"
            };
            add(kind, Some(to.pokemon), 0);
        }
        BattleEvent::Instructed { pokemon, .. } => add(INSTRUCT, Some(pokemon.pokemon), 0),
        BattleEvent::PledgeWaiting { pokemon, .. } => add("waiting", Some(pokemon.pokemon), 0),
        BattleEvent::PledgesCombined { .. } => add("combine", None, 0),
        _ => {}
    }
}

/// The Pokémon Showdown calls `who`: by its name on its side.
fn named(compiled: &Compiled, who: &Who) -> Option<PokemonId> {
    let index = compiled.names[who.side]
        .iter()
        .position(|name| *name == who.name)?;
    compiled.teams[who.side].get(index).copied()
}
