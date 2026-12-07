//! The rulings on a set's item, moves, ability and nature: `checkItem`, `checkMove`,
//! `checkAbility`, `checkNature`.

use crate::data;
use crate::format::legality::{MaxMove, ThingFacts};

use super::problem;
use super::problem::{Problem, ProblemKind};
use super::validator::{TeamValidator, nothing};
use super::verdict::{SetHas, Verdict};

impl<'d> TeamValidator<'d> {
    /// Showdown `checkItem(set, item, setHas)`; `None` is no item.
    pub fn check_item(
        &self,
        set_name: &str,
        item: Option<&ThingFacts>,
        set_has: &mut SetHas,
    ) -> Option<Problem> {
        use ProblemKind::*;
        let nothing = nothing();
        let item = item.unwrap_or(&nothing);
        let table = &self.table;
        set_has.insert(format!("item:{}", item.id));
        let id = if item.id.is_empty() {
            "noitem"
        } else {
            &item.id
        };
        match table.check(&format!("item:{id}"), None) {
            Verdict::Banned(reason) => {
                return problem::problem(
                    Banned,
                    if item.id.is_empty() {
                        format!("{set_name} not holding an item is {reason}.")
                    } else {
                        format!("{set_name}'s item {} is {reason}.", item.name)
                    },
                )
                .map(|p| p.by(format!("-item:{id}")));
            }
            Verdict::Allowed => return None,
            Verdict::Neutral => {}
        }
        if item.id.is_empty() {
            return None;
        }
        if let Verdict::Banned(_) = table.check("pokemontag:allitems", None) {
            return problem::problem(
                NotAllowed,
                format!(
                    "{set_name}'s item {} is not in the list of allowed items.",
                    item.name
                ),
            )
            .map(|p| p.by("-pokemontag:allitems"));
        }
        if let Some(nonstandard) = item.nonstandard.as_deref() {
            match table.check(&format!("pokemontag:{}", data::to_id(nonstandard)), None) {
                Verdict::Banned(reason) => {
                    return if nonstandard == "Unobtainable" {
                        problem::problem(
                            Unobtainable,
                            format!(
                                "{} is not obtainable without hacking or glitches.",
                                item.name
                            ),
                        )
                        .map(|p| p.by(format!("-pokemontag:{}", data::to_id(nonstandard))))
                    } else {
                        problem::problem(
                            Tagged,
                            format!(
                                "{set_name}'s item {} is tagged {nonstandard}, which is {reason}.",
                                item.name
                            ),
                        )
                        .map(|p| p.by(format!("-pokemontag:{}", data::to_id(nonstandard))))
                    };
                }
                Verdict::Allowed => return None,
                Verdict::Neutral => {}
            }
            if nonstandard != "Unobtainable" {
                return self.nonexistent_thing(set_name, "item", item, set_has);
            }
        }
        None
    }

    /// Showdown `checkMove(set, move, setHas)`.
    pub fn check_move(
        &self,
        set_name: &str,
        the_move: &ThingFacts,
        set_has: &mut SetHas,
    ) -> Option<Problem> {
        use ProblemKind::*;
        let table = &self.table;
        set_has.insert(format!("move:{}", the_move.id));
        match table.check(&format!("move:{}", the_move.id), None) {
            Verdict::Banned(reason) => {
                return problem::problem(
                    Banned,
                    format!("{set_name}'s move {} is {reason}.", the_move.name),
                )
                .map(|p| p.by(format!("-move:{}", the_move.id)));
            }
            Verdict::Allowed => return None,
            Verdict::Neutral => {}
        }
        if let Verdict::Banned(_) = table.check("pokemontag:allmoves", None) {
            return problem::problem(
                NotAllowed,
                format!(
                    "{set_name}'s move {} is not in the list of allowed moves.",
                    the_move.name
                ),
            )
            .map(|p| p.by("-pokemontag:allmoves"));
        }
        if let Some(nonstandard) = the_move.nonstandard.as_deref() {
            match table.check(&format!("pokemontag:{}", data::to_id(nonstandard)), None) {
                Verdict::Banned(reason) => {
                    return match nonstandard {
                        "Unobtainable" => {
                            let later = self.generation >= 9
                                && u32::from(the_move.generation) < self.generation;
                            problem::problem(
                                Unobtainable,
                                format!(
                                    "{} is not obtainable without hacking or glitches{}.",
                                    the_move.name,
                                    if later {
                                        format!(" in Gen {}", self.generation)
                                    } else {
                                        String::new()
                                    }
                                ),
                            )
                            .map(|p| p.by(format!("-pokemontag:{}", data::to_id(nonstandard))))
                        }
                        "Gigantamax" => {
                            let user = match &the_move.max {
                                Some(MaxMove::Gmax(user)) => user.clone(),
                                Some(MaxMove::Max(true)) => "true".into(),
                                _ => "undefined".into(),
                            };
                            problem::problem(
                                Gigantamax,
                                format!(
                                    "{} is not usable without Gigantamaxing its user, {user}.",
                                    the_move.name
                                ),
                            )
                            .map(|p| p.by(format!("-pokemontag:{}", data::to_id(nonstandard))))
                        }
                        _ => problem::problem(
                            Tagged,
                            format!(
                                "{set_name}'s move {} is tagged {nonstandard}, which is {reason}.",
                                the_move.name
                            ),
                        )
                        .map(|p| p.by(format!("-pokemontag:{}", data::to_id(nonstandard)))),
                    };
                }
                Verdict::Allowed => return None,
                Verdict::Neutral => {}
            }
            if nonstandard != "Unobtainable" {
                return self.nonexistent_thing(set_name, "move", the_move, set_has);
            }
        }
        None
    }

    /// Showdown `checkAbility(set, ability, setHas)`; `None` is no ability.
    pub fn check_ability(
        &self,
        set_name: &str,
        ability: Option<&ThingFacts>,
        set_has: &mut SetHas,
    ) -> Option<Problem> {
        self.check_kind(
            set_name,
            ability,
            set_has,
            "ability",
            "pokemontag:allabilities",
            "abilities",
        )
    }

    /// Showdown `checkNature(set, nature, setHas)`; `None` is no nature. (Showdown checks its
    /// whitelist as `allnatures`, without the `pokemontag:` the other four have.)
    pub fn check_nature(
        &self,
        set_name: &str,
        nature: Option<&ThingFacts>,
        set_has: &mut SetHas,
    ) -> Option<Problem> {
        self.check_kind(set_name, nature, set_has, "nature", "allnatures", "natures")
    }

    /// `checkAbility` and `checkNature`, which differ only in their names.
    fn check_kind(
        &self,
        set_name: &str,
        thing: Option<&ThingFacts>,
        set_has: &mut SetHas,
        kind: &str,
        whitelist: &str,
        plural: &str,
    ) -> Option<Problem> {
        use ProblemKind::*;
        let nothing = nothing();
        let thing = thing.unwrap_or(&nothing);
        let table = &self.table;
        set_has.insert(format!("{kind}:{}", thing.id));
        match table.check(&format!("{kind}:{}", thing.id), None) {
            Verdict::Banned(reason) => {
                return problem::problem(
                    Banned,
                    format!("{set_name}'s {kind} {} is {reason}.", thing.name),
                )
                .map(|p| p.by(format!("-{kind}:{}", thing.id)));
            }
            Verdict::Allowed => return None,
            Verdict::Neutral => {}
        }
        if let Verdict::Banned(_) = table.check(whitelist, None) {
            return problem::problem(
                NotAllowed,
                format!(
                    "{set_name}'s {kind} {} is not in the list of allowed {plural}.",
                    thing.name
                ),
            )
            .map(|p| p.by(format!("-{whitelist}")));
        }
        if let Some(nonstandard) = thing.nonstandard.as_deref() {
            match table.check(&format!("pokemontag:{}", data::to_id(nonstandard)), None) {
                Verdict::Banned(reason) => {
                    return problem::problem(
                        Tagged,
                        format!(
                            "{set_name}'s {kind} {} is tagged {nonstandard}, which is {reason}.",
                            thing.name
                        ),
                    )
                    .map(|p| p.by(format!("-pokemontag:{}", data::to_id(nonstandard))));
                }
                Verdict::Allowed => return None,
                Verdict::Neutral => {}
            }
            return self.nonexistent_thing(set_name, kind, thing, set_has);
        }
        None
    }

    /// The last check of an item, move, ability or nature: `-Nonexistent`.
    fn nonexistent_thing(
        &self,
        set_name: &str,
        kind: &str,
        thing: &ThingFacts,
        set_has: &mut SetHas,
    ) -> Option<Problem> {
        match self.table.check("nonexistent", Some(set_has)) {
            Verdict::Banned(_) => {
                let past = matches!(thing.nonstandard.as_deref(), Some("Past" | "Future"));
                Some(
                    Problem::new(
                        ProblemKind::Nonexistent,
                        if past {
                            format!(
                                "{set_name}'s {kind} {} does not exist in Gen {}.",
                                thing.name, self.generation
                            )
                        } else {
                            format!(
                                "{set_name}'s {kind} {} does not exist in this game.",
                                thing.name
                            )
                        },
                    )
                    .by("-nonexistent"),
                )
            }
            _ => None,
        }
    }
}
