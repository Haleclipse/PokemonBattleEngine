//! Showdown's messages against the events' (DESIGN.md §48.4.5, E5): at each checkpoint, the
//! boundary's lines of the kinds compared against the records the engines rendered since the last
//! checkpoint, kind by kind and Pokémon by Pokémon.
//!
//! - E5a, the hit messages: `-miss`, `-crit`, `-supereffective`, `-resisted`, `-hitcount`.
//! - E5b, the other moves' notices: Snatch's, After You's, Quash's, Dancer's, Lightning Rod's and
//!   Storm Drain's `-activate`, Instruct's `-singleturn`, a Pledge's `-waiting` and `-combine`.
//! - E5c, a Substitute taking a hit: `-activate|p|Substitute|[damage]` (`move: Substitute` from
//!   Gen 6); Endure's, Focus Band's and Sturdy's hold on 1 HP; confusion's and infatuation's
//!   `-activate` as their holder comes to move; `-ohko`; Perish Song's `-start|p|perishN`;
//!   Gravity's `-activate` on each Pokémon it brings down.
//! - E5d, the other `-activate`s of an event the engine had: Protect's (Max Guard's) block, Bide
//!   storing, `trapped`, a partial trap starting (not in Gen 1, whose binding says nothing),
//!   Skill Swap, Mimic's copy (`-start|p|Mimic|move` in Gen 1 and from Gen 5) and Sketch's (Gen
//!   2-4 write Mimic's line), Quick Claw, Spite, Lock-On and Mind Reader (counted, not named).
//! - E5e, the other `-activate`s of an event shown: the guards' blocks, the PP and items, a drag
//!   held, Court Change, the abilities shown as they act (`ACTIVATED_ABILITIES`).
//! - E5f, the side conditions': Sticky Web catching an entrant, Mist refusing a `boost()`'s drops
//!   (once, none for a secondary effect), Safeguard refusing a status, confusion or Yawn.
//! - E5g, the notices that had no trace: Pursuit, Destiny Bond, Gen 2's Rage building; the moves'
//!   own (`MoveActivated`: Beat Up, Trick, Heal Bell, Haze, the splits …; Magnitude's number);
//!   Feint's and the `[broken]` protections lifted; Misty and Electric Terrain's refusals;
//!   Poltergeist reading the item. Not compared: Celebrate's and Struggle's lines (their move
//!   lines say it all), and Own Tempo's, Insomnia's, Vital Spirit's and Gooey's (their `-immune`,
//!   `-fail` and `-ability` show the ability too: with the `-fail` / `-immune` comparison).
//!
//! - E5h, the refusals, first batch: every `cant` by its reason (Damp's and its kin's naming the
//!   holder; Shell Trap's an unsprung failure; Heal Block's on Pollen Puff, Showdown's FIXME, the
//!   target's refusal of its heal), `-prepare`, Gen 1-4's `-notarget`, `-immune|p|[ohko]` and
//!   `[from] ability: X` for `IMMUNE_ABILITIES`, `-block` for Ability Shield, Dynamax and Pastel
//!   Veil, a strong weather's `-fail`.
//! - E5h, second batch: the bare `-immune` (a type's, a move's own `onTryImmunity`, a status its
//!   effect carries, a drop a Substitute keeps out, Rototiller's airborne, Telekinesis's
//!   unliftable, Gen 7 Pollen Puff's ally), the absorbing abilities' where they took nothing,
//!   `-fail|target|st` and Uproar's, `-fail|target|unboost` once for a `boost()`.
//! - E5h, the bare `-fail` (R-M11-294), by whom `MoveFailed` names (`named`: the user, the target
//!   in Gen 1-2's `moveHit`, the target a move's own line names) and only where it is said
//!   (`shown`: not after a refusal's own line, Showdown's `null`); a heal at full HP
//!   (`-fail|p|heal`); a move's own `-fail|…|move: X` (a Substitute that cannot be made, Sky
//!   Drop's heavy target …), a weight move's at a Dynamax target, a strong weather keeping a
//!   weather move's off. Not compared: Showdown's after a Gen 2 Splash and its gen2 Substitute's
//!   `[block] Sketch` (the cartridge's "But nothing happened!", issues.md I243).
//! - E5h, third batch (R-M11-297): the typed refusals — `VolatileBlocked` (Own Tempo's confusion,
//!   Insomnia and its kin against Yawn, the veils' `-block`), Rest's user's Insomnia, Heal Bell's
//!   and Aromatherapy's allies and Soundproof's side refusal as `HitBlocked` — and Corrosive Gas's,
//!   Ally Switch's and Teatime's own `-fail`. Every `-immune` and `-block` line is compared; Own
//!   Tempo's, Insomnia's, Vital Spirit's, Gooey's and Tangling Hair's own lines too.
//!
//! `MESSAGES_DEBUG=1` prints each checkpoint's events, both engines'.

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

use super::log::who_from_text;
use super::model::{Compiled, Who};
use super::plan::ReplayReport;

/// How many of each message a checkpoint has: by kind, the Pokémon it names (a miss its user,
/// an `-activate` its holder, a hit message its target; `-combine` none) and a hit count's
/// number.
type Tally = BTreeMap<(&'static str, Option<PokemonId>, u8), usize>;

/// The kinds of a Pokémon's own line compared, as the oracle names them.
const KINDS: [&str; 6] = [
    "miss",
    "crit",
    "supereffective",
    "resisted",
    "hitcount",
    "waiting",
];

/// The abilities whose `-activate|p|ability: X` is compared as the ability shown (E5e); Guard
/// Dog's, Suction Cups', Telepathy's and Mimicry's are their own events'. Own Tempo's,
/// Insomnia's and Vital Spirit's are their cures alone, their refusals typed (R-M11-297); Gooey's
/// and Tangling Hair's are `-ability|p|X` but where Protective Pads kept the contact off
/// (`-activate`).
const ACTIVATED_ABILITIES: [&str; 40] = [
    "ability: Battle Bond",
    "ability: Commander",
    "ability: Cud Chew",
    "ability: Disguise",
    "ability: Emergency Exit",
    "ability: Forewarn",
    "ability: Gooey",
    "ability: Hadron Engine",
    "ability: Healer",
    "ability: Hydration",
    "ability: Ice Face",
    "ability: Immunity",
    "ability: Insomnia",
    "ability: Limber",
    "ability: Lingering Aroma",
    "ability: Mummy",
    "ability: Oblivious",
    "ability: Orichalcum Pulse",
    "ability: Own Tempo",
    "ability: Pastel Veil",
    "ability: Power Construct",
    "ability: Protosynthesis",
    "ability: Quark Drive",
    "ability: Quick Draw",
    "ability: Ripen",
    "ability: Rough Skin",
    "ability: Screen Cleaner",
    "ability: Shed Skin",
    "ability: Sticky Hold",
    "ability: Supreme Overlord",
    "ability: Symbiosis",
    "ability: Synchronize",
    "ability: Tangling Hair",
    "ability: Tera Shell",
    "ability: Tera Shift",
    "ability: Toxic Debris",
    "ability: Vital Spirit",
    "ability: Water Veil",
    "ability: Wimp Out",
    "ability: Zero to Hero",
];

/// The battle's generation, and the dex that names its abilities.
struct Era<'a> {
    generation: Generation,
    dex: &'a ResolvedDex,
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

/// A `cant` line's key, by its reason (the detail's first part).
fn cant_kind(reason: &str) -> Option<&'static str> {
    Some(match reason {
        "slp" => "cant slp",
        "par" => "cant par",
        "frz" => "cant frz",
        "flinch" => "cant flinch",
        "recharge" => "cant recharge",
        "Attract" => "cant Attract",
        "partiallytrapped" => "cant partiallytrapped",
        "ability: Truant" => "cant Truant",
        "nopp" => "cant nopp",
        "Disable" => "cant Disable",
        "move: Taunt" => "cant Taunt",
        "move: Imprison" => "cant Imprison",
        "move: Heal Block" => "cant Heal Block",
        "move: Gravity" => "cant Gravity",
        "move: Throat Chop" => "cant Throat Chop",
        "Focus Punch" => "cant Focus Punch",
        "Shell Trap" => "cant Shell Trap",
        // The holder's (`cant|holder|ability: Damp|move|[of] user`).
        "ability: Damp"
        | "ability: Dazzling"
        | "ability: Queenly Majesty"
        | "ability: Armor Tail" => "cant ability",
        _ => return None,
    })
}

/// An `-immune` line's key: a one-hit KO move's (`[ohko]`), an ability's (`[from] ability: X`;
/// Gen 4-5 Oblivious's `[from] Oblivious`).
fn immune_kind(detail: &str) -> Option<&'static str> {
    if detail == "[ohko]" {
        return Some("immune ohko");
    }
    // Own Tempo's `onHit` for a move's confusion.
    if detail == "confusion|[from] ability: Own Tempo" {
        return Some("immune confusion");
    }
    // Pastel Veil keeps poison off its holder twice over: its `onSetStatus` (`-immune`) and its
    // `onAllySetStatus`, the holder among the allies (`-block`). The two handlers tie and
    // Showdown's `speedSort` shuffles them, so the holder's refusal reads either way; the engine
    // has one event for it, keyed as the block (R-M11-314).
    if detail == "[from] ability: Pastel Veil" {
        return Some("block: Pastel Veil");
    }
    let first = detail.split('|').next()?;
    let name = first
        .strip_prefix("[from] ability: ")
        .or_else(|| (first == "[from] Oblivious").then_some("Oblivious"))?;
    IMMUNE_ABILITIES
        .into_iter()
        .find(|key| key.strip_prefix("immune: ") == Some(name))
}

/// A `-block` line's key.
fn block_kind(detail: &str) -> Option<&'static str> {
    Some(match detail.split('|').next()? {
        "item: Ability Shield" => "block: Ability Shield",
        "Dynamax" => "block: Dynamax",
        "ability: Pastel Veil" => "block: Pastel Veil",
        "ability: Sweet Veil" => "block: Sweet Veil",
        "ability: Flower Veil" => "block: Flower Veil",
        "ability: Aroma Veil" => "block: Aroma Veil",
        _ => return None,
    })
}

/// A veil's refusal, for its holder or an ally alike (`-block|p|ability: X|[of] holder`).
fn veil_kind(ability: AbilityId) -> Option<&'static str> {
    Some(match ability {
        AbilityId::PASTEL_VEIL => "block: Pastel Veil",
        AbilityId::SWEET_VEIL => "block: Sweet Veil",
        AbilityId::FLOWER_VEIL => "block: Flower Veil",
        AbilityId::AROMA_VEIL => "block: Aroma Veil",
        _ => return None,
    })
}

/// The abilities whose `-immune|p|[from] ability: X` is compared (E5h): a move's target's
/// (`MoveBlocked`: Heal Bell's and Aromatherapy's allies too), a status's (`StatusBlocked`, the
/// target's own), a volatile's (`VolatileBlocked`: Insomnia's and its kin's Yawn). An absorbing
/// one says it only where it took nothing (`AbsorbReactionHandler`).
const IMMUNE_ABILITIES: [&str; 29] = [
    "immune: Bulletproof",
    "immune: Comatose",
    "immune: Dry Skin",
    "immune: Earth Eater",
    "immune: Flash Fire",
    "immune: Good as Gold",
    "immune: Immunity",
    "immune: Insomnia",
    "immune: Leaf Guard",
    "immune: Levitate",
    "immune: Lightning Rod",
    "immune: Limber",
    "immune: Motor Drive",
    "immune: Oblivious",
    "immune: Overcoat",
    "immune: Purifying Salt",
    "immune: Sap Sipper",
    "immune: Shields Down",
    "immune: Soundproof",
    "immune: Storm Drain",
    "immune: Sturdy",
    "immune: Thermal Exchange",
    "immune: Vital Spirit",
    "immune: Volt Absorb",
    "immune: Water Absorb",
    "immune: Water Bubble",
    "immune: Well-Baked Body",
    "immune: Wind Rider",
    "immune: Wonder Guard",
];

/// The `-singleturn` effect compared.
const INSTRUCT: &str = "move: Instruct";

pub(super) fn compare_messages(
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

/// The kind an oracle event is compared as, with the Pokémon it names (none for `-combine`), or
/// none for a kind not compared.
fn showdown_kind(event: &Value) -> Option<(&'static str, Option<Who>)> {
    let who = || serde_json::from_value::<Who>(event["pokemon"].clone()).ok();
    match event["kind"].as_str()? {
        "activate"
            if matches!(
                event["args"][1].as_str(),
                Some("Substitute" | "move: Substitute")
            ) && event["args"][2].as_str() == Some("[damage]") =>
        {
            Some(("substitute", Some(who_from_text(&event["args"][0])?)))
        }
        // A protection taken down (`hitStepBreakProtect`): Feint's, the others' `[broken]`.
        "activate"
            if event["args"][1].as_str() == Some("move: Feint")
                || event["args"][2].as_str() == Some("[broken]") =>
        {
            Some(("broken", Some(who_from_text(&event["args"][0])?)))
        }
        // Gen 2's Substitute stopping a status move (`-activate|p|Substitute|[block] move`).
        "activate"
            if event["args"][1].as_str() == Some("Substitute")
                && event["args"][2]
                    .as_str()
                    .is_some_and(|block| block.starts_with("[block] ")) =>
        {
            Some(("substitute block", Some(who_from_text(&event["args"][0])?)))
        }
        "activate" => {
            let kind = activate_kind(event["args"][1].as_str()?)?;
            if matches!(kind, "lock-on" | "move: Court Change") {
                return Some((kind, None));
            }
            Some((kind, Some(who_from_text(&event["args"][0])?)))
        }
        "singleturn" if event["move"].as_str() == Some(INSTRUCT) => Some((INSTRUCT, who())),
        "combine" => Some(("combine", None)),
        "ohko" => Some(("ohko", None)),
        // Perish Song's count as the turn ends (`-start|p|perishN`; the use's are `[silent]`).
        "start"
            if event["args"][1]
                .as_str()
                .is_some_and(|effect| effect.starts_with("perish"))
                && event["args"].as_array().is_some_and(|args| args.len() == 2) =>
        {
            Some(("perish", Some(who_from_text(&event["args"][0])?)))
        }
        // Mimic's copy as later generations write it (`-start|p|Mimic|move`).
        "start" if event["args"][1].as_str() == Some("Mimic") => {
            Some(("mimic", Some(who_from_text(&event["args"][0])?)))
        }
        // Mimicry's change on a terrain (`-start|p|typechange|T|[from] ability: Mimicry`): its
        // `-activate` without one.
        "start"
            if event["args"][1].as_str() == Some("typechange")
                && event["args"][3].as_str() == Some("[from] ability: Mimicry") =>
        {
            Some(("ability: Mimicry", Some(who_from_text(&event["args"][0])?)))
        }
        // Hadron Engine setting Electric Terrain names its holder in `[of]`; with the terrain up
        // it is an `-activate`.
        "fieldstart" if event["args"][1].as_str() == Some("[from] ability: Hadron Engine") => {
            let of = event["args"][2].as_str()?.strip_prefix("[of] ")?;
            Some((
                "ability: Hadron Engine",
                Some(who_from_text(&Value::from(of))?),
            ))
        }
        // Orichalcum Pulse under a strong weather (`-ability|p|Orichalcum Pulse|[from] …|[fail]`).
        "ability"
            if event["args"][1].as_str() == Some("Orichalcum Pulse")
                && event["args"]
                    .as_array()
                    .is_some_and(|args| args.iter().any(|arg| arg == "[fail]")) =>
        {
            Some((
                "ability: Orichalcum Pulse",
                Some(who_from_text(&event["args"][0])?),
            ))
        }
        // Sturdy holding a hit, Gooey and Tangling Hair answering a contact (`-ability|p|X`, no
        // `[from]`).
        "ability" if event["args"].as_array().is_some_and(|args| args.len() == 2) => {
            let kind = match event["args"][1].as_str()? {
                "Sturdy" => "ability: Sturdy",
                "Gooey" => "ability: Gooey",
                "Tangling Hair" => "ability: Tangling Hair",
                _ => return None,
            };
            Some((kind, Some(who_from_text(&event["args"][0])?)))
        }
        // E5h: the Pokémon that cannot move, by its reason.
        "cant" => Some((
            cant_kind(event["detail"].as_str()?.split('|').next()?)?,
            who(),
        )),
        // A two-turn move's charge (Chilly Reception's `[premajor]` is a line only).
        "prepare" if event["move"].as_str() != Some("Chilly Reception") => Some(("prepare", who())),
        // Gen 1-4 (Gen 5+ write `-fail`); Gen 1's names no one.
        "notarget" => Some(("notarget", who())),
        // A bare `-immune`: a type's, a move's own (`onTryImmunity`), a status its effect carries.
        "immune" if event["detail"].is_null() => Some(("immune", who())),
        "immune" => Some((immune_kind(event["detail"].as_str()?)?, who())),
        // The status the effect carries, held already (`-fail|target|st`); an uproar keeping a
        // sleep off (`-fail|target|slp|[from] Uproar`).
        "fail"
            if event["detail"].as_str().is_some_and(|detail| {
                matches!(detail, "psn" | "tox" | "par" | "slp" | "brn" | "frz")
            }) =>
        {
            Some(("fail status", who()))
        }
        "fail"
            if event["detail"]
                .as_str()
                .is_some_and(|detail| detail.starts_with("slp|[from] Uproar")) =>
        {
            Some(("fail uproar", who()))
        }
        "block" => Some((block_kind(event["detail"].as_str()?)?, who())),
        // R-M11-294: a bare `-fail`; a move's own (`-fail|p|move: X`: a Substitute that cannot be
        // made, `[weak]`; Corrosive Gas, Ally Switch, Teatime, R-M11-297); a weight move at a
        // Dynamax target (`-fail|user|Dynamax`).
        "fail"
            if event["detail"].is_null()
                || event["detail"].as_str() == Some("Dynamax")
                || event["detail"].as_str().is_some_and(|detail| {
                    detail.starts_with("move: ") || detail.starts_with("[from] ability: ")
                }) =>
        {
            Some(("fail", who()))
        }
        "fail" if event["detail"].as_str() == Some("heal") => Some(("fail heal", who())),
        "fail"
            if event["detail"]
                .as_str()
                .is_some_and(|detail| detail.starts_with("unboost")) =>
        {
            Some(("unboost", who()))
        }
        // A strong weather stopping a move (`-fail|user|move|[from] Desolate Land`), or keeping a
        // weather move's off (`setWeather`: `-fail|user|move|[from] desolateland`).
        "fail"
            if event["detail"].as_str().is_some_and(|detail| {
                [
                    "Desolate Land",
                    "Primordial Sea",
                    "desolateland",
                    "primordialsea",
                    "deltastream",
                ]
                .iter()
                .any(|weather| detail.ends_with(&format!("|[from] {weather}")))
            }) =>
        {
            Some(("fail weather", who()))
        }
        kind => {
            let kind = KINDS.into_iter().find(|known| *known == kind)?;
            Some((kind, who()))
        }
    }
}

/// The kind an `-activate` effect is compared as (the Pokémon it names first), or none for one
/// not compared.
fn activate_kind(effect: &str) -> Option<&'static str> {
    Some(match effect {
        // E5b.
        "move: Snatch" => "move: Snatch",
        "move: After You" => "move: After You",
        "move: Quash" => "move: Quash",
        "ability: Dancer" => "ability: Dancer",
        "ability: Lightning Rod" => "ability: Lightning Rod",
        "ability: Storm Drain" => "ability: Storm Drain",
        // E5c.
        "move: Endure" => "move: Endure",
        "item: Focus Band" => "item: Focus Band",
        "move: Gravity" => "gravity",
        "confusion" => "confusion",
        "move: Attract" => "attract",
        // E5d.
        "move: Protect" | "Protect" | "move: Max Guard" => "protect",
        "move: Bide" | "Bide" => "bide",
        "trapped" => "trapped",
        "move: Wrap" | "move: Bind" | "move: Fire Spin" | "move: Sand Tomb" | "move: Whirlpool"
        | "move: Clamp" | "move: Infestation" | "move: Magma Storm" | "move: Snap Trap"
        | "move: Thunder Cage" => "partial trap",
        "Skill Swap" | "move: Skill Swap" => "skill swap",
        "move: Mimic" => "mimic",
        "move: Sketch" => "sketch",
        "item: Quick Claw" => "item: Quick Claw",
        "move: Spite" => "spite",
        "move: Lock-On" | "move: Mind Reader" => "lock-on",
        // E5e: the guards' blocks (Gen 5's Quick Guard without its prefix).
        "move: Wide Guard" => "move: Wide Guard",
        "move: Quick Guard" | "Quick Guard" => "move: Quick Guard",
        "move: Mat Block" => "move: Mat Block",
        "move: Crafty Shield" => "move: Crafty Shield",
        "move: Psychic Terrain" => "move: Psychic Terrain",
        "item: Safety Goggles" => "item: Safety Goggles",
        // Items and PP.
        "move: Grudge" => "move: Grudge",
        "item: Leppa Berry" => "item: Leppa Berry",
        "item: Mystery Berry" => "item: Mystery Berry",
        "move: Eerie Spell" => "move: Eerie Spell",
        "item: Custap Berry" => "item: Custap Berry",
        "item: Protective Pads" => "item: Protective Pads",
        "move: Powder" => "move: Powder",
        // A drag held, a court changed.
        "move: Ingrain" => "move: Ingrain",
        "ability: Suction Cups" => "ability: Suction Cups",
        "ability: Guard Dog" => "ability: Guard Dog",
        "ability: Telepathy" => "ability: Telepathy",
        "ability: Mimicry" => "ability: Mimicry",
        "move: Court Change" => "move: Court Change",
        // E5f: the side conditions' (Gen 1-2's Mist the holder's).
        "move: Sticky Web" => "move: Sticky Web",
        "move: Mist" => "move: Mist",
        "move: Safeguard" => "move: Safeguard",
        // E5g: Pursuit's on the Pokémon leaving, Destiny Bond's holder, Gen 2's Rage building
        // (the oracle's gen2 Rage).
        "move: Pursuit" => "move: Pursuit",
        "move: Destiny Bond" => "move: Destiny Bond",
        "move: Rage" => "move: Rage",
        // The moves' own (`MoveActivated`, Magnitude's `MagnitudeDrawn`).
        "move: Beat Up" => "move: Beat Up",
        "move: Trick" => "move: Trick",
        "move: Heal Bell" => "move: Heal Bell",
        "move: Aromatherapy" => "move: Aromatherapy",
        "move: Haze" => "move: Haze",
        "move: Power Split" => "move: Power Split",
        "move: Guard Split" => "move: Guard Split",
        "move: Speed Swap" => "move: Speed Swap",
        "move: Tidy Up" => "move: Tidy Up",
        "move: Fickle Beam" => "move: Fickle Beam",
        "move: Magnitude" => "move: Magnitude",
        "move: Poltergeist" => "move: Poltergeist",
        "move: Misty Terrain" => "move: Misty Terrain",
        "move: Electric Terrain" => "move: Electric Terrain",
        // Orichalcum Pulse setting the sun (`-activate|p|Orichalcum Pulse|[source]`).
        "Orichalcum Pulse" => "ability: Orichalcum Pulse",
        effect => {
            return ACTIVATED_ABILITIES
                .into_iter()
                .find(|ability| *ability == effect);
        }
    })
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
