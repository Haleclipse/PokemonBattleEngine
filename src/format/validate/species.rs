//! The rulings on a set's species: `getValidationSpecies`, `validateForme` and `checkSpecies`.

use std::borrow::Cow;

use crate::data;
use crate::format::legality::{BattleOnly, SpeciesFacts, TAGS};
use crate::format::set::{Stats, TeamSet};

use super::problem;
use super::problem::{Problem, ProblemKind};
use super::validator::TeamValidator;
use super::verdict::{SetHas, Verdict};

/// The set a species ruling reads: its Gigantamax flag and its ability.
#[derive(Debug, Clone, Default)]
pub struct SpeciesSet<'a> {
    pub ability: &'a str,
    pub gigantamax: bool,
}

/// The tags whose ban means a thing is not in the game (`checkSpecies`'s `EXISTENCE_TAG`).
const EXISTENCE_TAGS: [&str; 7] = [
    "past",
    "future",
    "lgpe",
    "unobtainable",
    "cap",
    "custom",
    "nonexistent",
];

/// Showdown's Nonexistent tag on a nonstandard value.
fn nonexistent_tag(nonstandard: Option<&str>) -> bool {
    nonstandard.is_some_and(|value| !value.is_empty() && value != "Unobtainable")
}

/// JavaScript `n.toString(2)` of an integer.
fn js_binary(value: i32) -> String {
    if value < 0 {
        format!("-{:b}", value.unsigned_abs())
    } else {
        format!("{value:b}")
    }
}

/// JavaScript `parseInt(text, 2)`: an optional sign, then the leading binary digits; none is
/// NaN.
fn js_parse_binary(text: &str) -> Option<i64> {
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    let digits: String = digits
        .chars()
        .take_while(|c| *c == '0' || *c == '1')
        .collect();
    if digits.is_empty() {
        return None;
    }
    i64::from_str_radix(&digits, 2)
        .ok()
        .map(|value| sign * value)
}

impl<'d> TeamValidator<'d> {
    /// Showdown `getValidationSpecies(set)`: the species the set is out of battle (Battle Bond
    /// Greninja, Own Tempo Rockruff) and the one its tier is judged by (its Mega, its Primal,
    /// its Crowned forme, Mega Rayquaza where Dragon Ascent makes it).
    pub fn validation_species(
        &self,
        set: &TeamSet,
    ) -> (Cow<'d, SpeciesFacts>, Cow<'d, SpeciesFacts>) {
        let species = self.species(&set.species);
        let item = self.item(&set.item);
        let ability = self.ability(&set.ability);
        let obtainable_formes = self.table.has("obtainableformes");
        let mut out_of_battle = species.clone();
        let mut tier = species.clone();
        let base = data::to_id(&species.base_species);
        if ability.id == "battlebond" && base == "greninja" {
            out_of_battle = self.species("greninjabond");
            if obtainable_formes {
                tier = out_of_battle.clone();
            }
        }
        if ability.id == "owntempo" && base == "rockruff" {
            out_of_battle = self.species("rockruffdusk");
            if obtainable_formes {
                tier = out_of_battle.clone();
            }
        }
        if obtainable_formes {
            let can_mega_evolve = self.generation <= 7 || self.table.has("+pokemontag:past");
            let mega = item
                .mega_stone
                .as_ref()
                .and_then(|stones| stones.get(&species.name));
            let moves: Vec<String> = set.moves.iter().map(|m| data::to_id(m)).collect();
            if let Some(mega) = mega {
                tier = self.species(mega);
            } else if item.id == "redorb" && species.id == "groudon" {
                tier = self.species("Groudon-Primal");
            } else if item.id == "blueorb" && species.id == "kyogre" {
                tier = self.species("Kyogre-Primal");
            } else if can_mega_evolve
                && species.id == "rayquaza"
                && moves.iter().any(|m| m == "dragonascent")
                && !self.table.has("megarayquazaclause")
            {
                tier = self.species("Rayquaza-Mega");
            } else if item.id == "rustedsword" && species.id == "zacian" {
                tier = self.species("Zacian-Crowned");
            } else if item.id == "rustedshield" && species.id == "zamazenta" {
                tier = self.species("Zamazenta-Crowned");
            }
        }
        (out_of_battle, tier)
    }

    /// Showdown `validateForme(set)`: the forme a set starts the battle in. A battle-only forme
    /// (a Mega, Darmanitan-Zen, Meloetta-Pirouette) becomes its out-of-battle one; a forme an
    /// item or a move makes (a Plate's Arceus, Keldeo-Resolute) needs it; a few formes take the
    /// set's moves or ability with them. The set comes back normalised.
    pub fn validate_forme(&self, set: &mut TeamSet) -> Vec<Problem> {
        let mut problems = Vec::new();
        let mut forme = |message: String| {
            problems.push(Problem::new(ProblemKind::Forme, message));
        };
        let name = if set.name.is_empty() {
            set.species.clone()
        } else {
            set.name.clone()
        };
        let item = self.item(&set.item);
        let species = self.species(&set.species);
        let move_ids =
            |set: &TeamSet| -> Vec<String> { set.moves.iter().map(|m| data::to_id(m)).collect() };
        let knows = |set: &TeamSet, id: &str| move_ids(set).iter().any(|m| m == id);
        if species.name == "Necrozma-Ultra" {
            let which =
                u8::from(knows(set, "sunsteelstrike")) + 2 * u8::from(knows(set, "moongeistbeam"));
            if item.name != "Ultranecrozium Z" {
                // Necrozma-Ultra transforms from one of two formes, neither the base one.
                forme("Necrozma-Ultra must start the battle holding Ultranecrozium Z.".into());
            } else if which == 1 {
                set.species = "Necrozma-Dusk-Mane".into();
                set.ability = "Prism Armor".into();
            } else if which == 2 {
                set.species = "Necrozma-Dawn-Wings".into();
                set.ability = "Prism Armor".into();
            } else {
                forme(
                    "Necrozma-Ultra must start the battle as Necrozma-Dusk-Mane or \
                     Necrozma-Dawn-Wings holding Ultranecrozium Z. Please specify which Necrozma \
                     it should start as."
                        .into(),
                );
            }
        } else if species.base_species == "Zygarde" {
            if species.name == "Zygarde-Complete" || species.name == "Zygarde-Mega" {
                forme(format!(
                    "{} must start the battle as Zygarde or Zygarde-10% with Power Construct. \
                     Please specify which Zygarde it should start as.",
                    species.name
                ));
            }
            if item.id == "zygardite" && set.ability != "Power Construct" {
                forme(
                    "Zygarde holding Zygardite can only Mega Evolve with the Power Construct \
                     ability."
                        .into(),
                );
            }
        } else if species.base_species == "Terapagos" {
            set.species = "Terapagos".into();
            set.ability = "Tera Shift".into();
        } else if let Some(battle_only) = &species.battle_only {
            if let Some(required) = &species.required_ability
                && set.ability != *required
            {
                // Darmanitan-Zen
                forme(format!(
                    "{} transforms in-battle with {required}, please fix its ability.",
                    species.name
                ));
            }
            if let Some(items) = &species.required_items
                && !items.contains(&item.name)
            {
                // A Mega or a Primal
                forme(format!(
                    "{} transforms in-battle with {}, please fix its item.",
                    species.name,
                    species.required_item.as_deref().unwrap_or("undefined")
                ));
            }
            if let Some(required) = &species.required_move
                && !knows(set, &data::to_id(required))
            {
                // Meloetta-Pirouette, Rayquaza-Mega
                forme(format!(
                    "{} transforms in-battle with {required}, please fix its moves.",
                    species.name
                ));
            }
            // The two battle-only formes of several (Ultra Necrozma, Complete Zygarde) were
            // handled above.
            if let BattleOnly::One(out_of_battle) = battle_only {
                set.species = out_of_battle.clone();
            }
        } else {
            if let Some(items) = &species.required_items
                && !items.contains(&item.name)
            {
                let wanted = items.join(" or ");
                if self.generation >= 8
                    && (species.base_species == "Arceus" || species.base_species == "Silvally")
                {
                    forme(format!("{name} needs to hold {wanted}."));
                    forme(
                        "(It will revert to its Normal forme if you remove the item or give it a \
                         different item.)"
                            .into(),
                    );
                } else {
                    // A Memory, a Drive, the Griseous Orb, a Plate, a Z-Crystal: forme mismatch.
                    let base = self.species(species.changes_from.as_deref().unwrap_or_default());
                    forme(format!(
                        "{name} needs to hold {wanted} to be in its {} forme.",
                        species.forme.as_deref().unwrap_or_default()
                    ));
                    forme(format!(
                        "(It will revert to its {} forme if you remove the item or give it a \
                         different item.)",
                        base.base_forme.as_deref().unwrap_or("base")
                    ));
                }
            }
            if let Some(required) = &species.required_move
                && !knows(set, &data::to_id(required))
            {
                let base = self.species(species.changes_from.as_deref().unwrap_or_default());
                forme(format!(
                    "{name} needs to know the move {required} to be in its {} forme.",
                    species.forme.as_deref().unwrap_or_default()
                ));
                forme(format!(
                    "(It will revert to its {} forme if it forgets the move.)",
                    // A species' `baseForme` is `''` when it has none.
                    base.base_forme.as_deref().unwrap_or_default()
                ));
            }
            // A set of the base species takes its item's forme (Arceus, Genesect, Giratina,
            // Silvally).
            if let Some(forced) = &item.forced_forme
                && species.name == self.species(forced).base_species
            {
                set.species = forced.clone();
            }
        }
        if species.name == "Pikachu-Cosplay" {
            // The move as written, not its id.
            const COSPLAY: [(&str, &str); 5] = [
                ("meteormash", "Pikachu-Rock-Star"),
                ("iciclecrash", "Pikachu-Belle"),
                ("drainingkiss", "Pikachu-Pop-Star"),
                ("electricterrain", "Pikachu-PhD"),
                ("flyingpress", "Pikachu-Libre"),
            ];
            if let Some((_, cosplay)) = set
                .moves
                .iter()
                .find_map(|m| COSPLAY.iter().find(|(id, _)| id == m))
            {
                set.species = (*cosplay).into();
            }
        }
        if species.name == "Keldeo" && knows(set, "secretsword") && self.generation >= 8 {
            set.species = "Keldeo-Resolute".into();
        }
        let behemoth = match species.name.as_str() {
            "Zacian-Crowned" => Some("behemothblade"),
            "Zamazenta-Crowned" => Some("behemothbash"),
            _ => None,
        };
        if let Some(behemoth) = behemoth
            && let Some(index) = move_ids(set).iter().position(|m| m == behemoth)
        {
            set.moves[index] = "ironhead".into();
        }
        if species.base_species == "Hoopa" && self.generation >= 9 {
            if species.name == "Hoopa" && knows(set, "hyperspacefury") {
                forme(
                    "In Generation 9, Hoopa cannot run Hyperspace Fury because it gets replaced \
                     with Hyperspace Hole upon changing forme."
                        .into(),
                );
            } else if species.name == "Hoopa-Unbound" && knows(set, "hyperspacehole") {
                forme(
                    "In Generation 9, Hoopa-Unbound cannot run Hyperspace Hole because it gets \
                     replaced with Hyperspace Fury upon changing forme."
                        .into(),
                );
            }
        }
        if species.base_species == "Greninja" && data::to_id(&set.ability) == "battlebond" {
            set.species = "Greninja-Bond".into();
        }
        if species.base_species == "Rockruff" && data::to_id(&set.ability) == "owntempo" {
            set.species = "Rockruff-Dusk".into();
        }
        if species.base_species == "Unown" && self.generation == 2 {
            // The letter the DVs give (Atk, Def, Spe, Spc: two middle bits each).
            let ivs = set.ivs.unwrap_or(Stats::filled(31));
            let bits: String = [ivs.atk, ivs.def, ivs.spe, ivs.spa]
                .iter()
                .map(|iv| {
                    let binary = js_binary(*iv);
                    let padded = format!("{binary:0>5}");
                    padded.chars().skip(1).take(2).collect::<String>()
                })
                .collect();
            let expected = js_parse_binary(&bits)
                .map(|value| char::from(u8::try_from(value / 10 + 65).unwrap_or(0)))
                .unwrap_or('\0');
            let letter = species.forme.as_deref().unwrap_or("A");
            if letter != expected.to_string() {
                forme(format!(
                    "Unown has forme {letter}, but its DVs give it the forme {expected}."
                ));
            }
        }
        problems
    }

    /// Showdown `checkSpecies(set, species, tierSpecies, setHas)`: `tier_species` is what the
    /// set is validated as (its Mega, its Primal, its Crowned forme …).
    pub fn check_species(
        &self,
        set: &SpeciesSet<'_>,
        species: &SpeciesFacts,
        tier_species: &SpeciesFacts,
        set_has: &mut SetHas,
    ) -> Option<Problem> {
        use ProblemKind::*;
        let table = &self.table;
        let mut species = species;
        // https://www.smogon.com/forums/posts/8659168
        if (tier_species.id == "zamazentacrowned" && species.id == "zamazenta")
            || (tier_species.id == "zaciancrowned" && species.id == "zacian")
        {
            species = tier_species;
        }
        let distinct = tier_species.id != species.id;
        set_has.insert(format!("pokemon:{}", species.id));
        set_has.insert(format!(
            "basepokemon:{}",
            data::to_id(&species.base_species)
        ));
        let mut is_mega = false;
        if distinct {
            set_has.insert(format!("pokemon:{}", tier_species.id));
            if tier_species.mega || tier_species.primal {
                set_has.insert("pokemontag:mega".into());
                is_mega = true;
            }
        }
        let mut is_gmax = false;
        if tier_species.can_gigantamax.is_some() && set.gigantamax {
            set_has.insert(format!("pokemon:{}gmax", tier_species.id));
            is_gmax = true;
        }
        let ability = data::to_id(set.ability);
        if tier_species.base_species == "Greninja" && ability == "battlebond" {
            set_has.insert("pokemon:greninjabond".into());
        }
        if tier_species.base_species == "Rockruff" && ability == "owntempo" {
            set_has.insert("pokemon:rockruffdusk".into());
        }
        let tier_id = |tier: &Option<String>| data::to_id(tier.as_deref().unwrap_or_default());
        set_has.insert(format!("pokemontag:{}", tier_id(&tier_species.tier)));
        let doubles = match tier_species.doubles_tier.as_deref() {
            Some("(DUU)") => "DNU".to_string(),
            other => other.unwrap_or_default().to_string(),
        };
        set_has.insert(format!("pokemontag:{}", data::to_id(&doubles)));
        set_has.insert(format!(
            "pokemontag:nd{}",
            tier_id(&tier_species.nat_dex_tier)
        ));

        if tier_species.can_gigantamax.is_none() && set.gigantamax {
            return problem::problem(
                Gigantamax,
                format!(
                    "{} cannot Gigantamax but is flagged as being able to.",
                    tier_species.name
                ),
            );
        }
        match table.check(&format!("pokemon:{}", species.id), None) {
            Verdict::Banned(reason) => {
                return problem::problem(Banned, format!("{} is {reason}.", species.name))
                    .map(|p| p.by(format!("-pokemon:{}", species.id)));
            }
            Verdict::Allowed => return None,
            Verdict::Neutral => {}
        }
        if distinct {
            match table.check(&format!("pokemon:{}", tier_species.id), None) {
                Verdict::Banned(reason) => {
                    return problem::problem(Banned, format!("{} is {reason}.", tier_species.name))
                        .map(|p| p.by(format!("-pokemon:{}", tier_species.id)));
                }
                Verdict::Allowed => return None,
                Verdict::Neutral => {}
            }
        }
        if is_mega && let Verdict::Banned(reason) = table.check("pokemontag:mega", Some(set_has)) {
            return problem::problem(Banned, format!("Mega evolutions are {reason}."))
                .map(|p| p.by("-pokemontag:mega"));
        }
        if is_gmax
            && let Verdict::Banned(reason) =
                table.check(&format!("pokemon:{}gmax", tier_species.id), None)
        {
            return problem::problem(
                Banned,
                format!("Gigantamaxing {} is {reason}.", species.name),
            )
            .map(|p| p.by(format!("-pokemon:{}gmax", tier_species.id)));
        }
        let base = data::to_id(&species.base_species);
        match table.check(&format!("basepokemon:{base}"), None) {
            Verdict::Banned(reason) => {
                return problem::problem(Banned, format!("{} is {reason}.", species.name))
                    .map(|p| p.by(format!("-basepokemon:{base}")));
            }
            // An unbanned base species is not its nonstandard formes (unbanning Pichu does not
            // allow Pichu-Spiky-Eared outside Gen 4).
            Verdict::Allowed => {
                if self
                    .legality
                    .species(&base)
                    .is_some_and(|base| base.nonstandard == species.nonstandard)
                {
                    return None;
                }
            }
            Verdict::Neutral => {}
        }
        // `-Nonexistent` is complicated in what trumps it: `+Mythical` should not unban
        // Shaymin in Gen 1.
        let mut nonexistent = if nonexistent_tag(tier_species.nonstandard.as_deref()) {
            table.check("nonexistent", None)
        } else {
            Verdict::Neutral
        };
        for rule in &table.tag_rules {
            if rule.starts_with('*') {
                continue;
            }
            let tag_id = &rule[12..];
            let Some(tag) = TAGS.iter().find(|tag| tag.id == tag_id) else {
                continue;
            };
            if !tag.matches(tier_species) {
                continue;
            }
            let existence = EXISTENCE_TAGS.contains(&tag_id);
            if rule.starts_with('+') {
                // `+CAP` trumps `-Nonexistent`, most tags do not.
                if !existence && matches!(nonexistent, Verdict::Banned(_)) {
                    continue;
                }
                return None;
            }
            if existence {
                nonexistent = Verdict::Banned("banned".into());
                break;
            }
            let reason = match table.check(&rule[1..], None) {
                Verdict::Banned(reason) => reason,
                _ => "banned".into(),
            };
            return problem::problem(
                Tagged,
                format!(
                    "{} is tagged {}, which is {reason}.",
                    species.name, tag.name
                ),
            )
            .map(|p| p.by(rule.clone()));
        }
        match nonexistent {
            Verdict::Banned(_) => {
                let name = &tier_species.name;
                let generation = self.generation;
                return (match tier_species.nonstandard.as_deref() {
                    Some("Past" | "Future") => problem::problem(
                        Nonexistent,
                        format!("{name} does not exist in Gen {generation}."),
                    ),
                    Some("LGPE") => problem::problem(
                        Nonexistent,
                        format!(
                            "{name} does not exist in this game, only in Let's Go Pikachu/Eevee."
                        ),
                    ),
                    Some("CAP") => problem::problem(
                        Nonexistent,
                        format!("{name} is a CAP and does not exist in this game."),
                    ),
                    Some("Unobtainable") => problem::problem(
                        Unobtainable,
                        format!("{name} is not possible to obtain in this game."),
                    ),
                    Some("Gigantamax") => problem::problem(
                        Nonexistent,
                        format!(
                            "{name} is a placeholder for a Gigantamax sprite, not a real Pokémon. \
                             (This message is likely to be a validator bug.)"
                        ),
                    ),
                    _ => problem::problem(
                        Nonexistent,
                        format!("{name} does not exist in this game."),
                    ),
                })
                .map(|p| p.by("-nonexistent"));
            }
            Verdict::Allowed => return None,
            Verdict::Neutral => {}
        }
        // A species that can Gigantamax whose Gigantamax Factor cannot be had.
        if tier_species.gmax_unreleased && set.gigantamax {
            match table.check("pokemontag:unobtainable", None) {
                Verdict::Banned(_) => {
                    return problem::problem(
                        Unobtainable,
                        format!(
                            "{} is flagged as gigantamax, but it cannot gigantamax without \
                             hacking or glitches.",
                            tier_species.name
                        ),
                    )
                    .map(|p| p.by("-pokemontag:unobtainable"));
                }
                Verdict::Allowed => return None,
                Verdict::Neutral => {}
            }
        }
        if let Verdict::Banned(_) = table.check("pokemontag:allpokemon", None) {
            return problem::problem(
                NotAllowed,
                format!("{} is not in the list of allowed pokemon.", species.name),
            )
            .map(|p| p.by("-pokemontag:allpokemon"));
        }
        None
    }
}
