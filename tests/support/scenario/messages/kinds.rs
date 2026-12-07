//! The kinds the lines and the records are compared by: a Showdown line's kind, an `-activate`'s,
//! a `cant`'s, an immunity's, a block's.

use pokemon_battle_engine::ids::AbilityId;
use serde_json::Value;

use crate::support::scenario::log::who_from_text;
use crate::support::scenario::model::Who;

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
pub(super) const ACTIVATED_ABILITIES: [&str; 40] = [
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
pub(super) fn veil_kind(ability: AbilityId) -> Option<&'static str> {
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
pub(super) const IMMUNE_ABILITIES: [&str; 29] = [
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
pub(super) const INSTRUCT: &str = "move: Instruct";

/// The kind an oracle event is compared as, with the Pokémon it names (none for `-combine`), or
/// none for a kind not compared.
pub(super) fn showdown_kind(event: &Value) -> Option<(&'static str, Option<Who>)> {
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
