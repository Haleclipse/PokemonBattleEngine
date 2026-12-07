//! A validation problem: its kind, its wording, where in the set it is and the rule it breaks.

/// What kind of problem a ruling found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum ProblemKind {
    /// Banned by name (or its Mega Evolution, its Gigantamax).
    Banned,
    /// Banned by a tag (`is tagged Uber, which is banned`).
    Tagged,
    /// Not in this game (another generation's, Let's Go's, a CAP).
    Nonexistent,
    /// In the game, but not to be had without hacking.
    Unobtainable,
    /// Not on the format's whitelist (`-All Pokemon` …).
    NotAllowed,
    /// The Gigantamax flag where it cannot be (or a G-Max Move without it).
    Gigantamax,
    /// A forme the set cannot start the battle in, or without what it needs.
    Forme,
    /// EVs, IVs (DVs), Hidden Power, and what Gen 2's DVs fix.
    Stats,
    /// A name that names nothing, or a value that is none (a species, an item, an ability, a
    /// move, a nature, a Hidden Power or Terastal type, the happiness).
    Invalid,
    /// Below the minimum level, above the maximum, or below its evolution's.
    Level,
    /// No ability, one the species cannot have, a Hidden Ability it cannot have so.
    Ability,
    /// No moves, too many, the same twice, or moves its origin rules out.
    Moves,
    /// A combination banned on one Pokémon.
    Combination,
    /// A rule's own check of a set (OHKO Clause, Sleep Moves Clause …).
    Clause,
    /// A nickname too long, or another species' name.
    Nickname,
    /// A gender the set cannot have.
    Gender,
    /// An item the species cannot hold (Gen 4's Griseous Orb).
    Item,
    /// A Terastal type the species cannot have.
    Tera,
    /// The team's size, or a team rule (one Gen 3 Deoxys forme, one Let's Go starter).
    Team,
    /// A move the set cannot learn, a moveset it cannot have together, an event it does not
    /// match.
    Learnset,
}

/// A problem with a team, worded as Showdown words it — and, for a program to act on it
/// (DESIGN.md §45.6), where it is and which rule it breaks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub kind: ProblemKind,
    pub message: String,
    pub location: ProblemLocation,
    /// The rule broken, where one is: the rule table's key of a ban (`-pokemon:mewtwo`,
    /// `-pokemontag:uber`, `-nonexistent`) or a team rule's id (`speciesclause`,
    /// `itemclause`); `None` for an obtainability ruling of the validator's own.
    pub rule: Option<String>,
}

/// Where in the team a problem is: the registered set (none for the team as a whole) and the
/// part of it (none where Showdown's ruling spans several).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProblemLocation {
    pub set: Option<usize>,
    pub field: Option<SetField>,
}

/// A part of a set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetField {
    Name,
    Species,
    Item,
    Ability,
    Nature,
    /// The moveset as a whole (none, too many, a copy, a combination).
    Moves,
    /// One move, by its index in the set.
    Move(usize),
    Evs,
    Ivs,
    Level,
    Gender,
    Happiness,
    HpType,
    TeraType,
    /// Where the set comes from: an event, Pokémon GO, an egg's fathers.
    Origin,
}

impl Problem {
    pub fn new(kind: ProblemKind, message: String) -> Self {
        Self {
            kind,
            message,
            location: ProblemLocation::default(),
            rule: None,
        }
    }

    /// The problem at `field`.
    pub fn at(mut self, field: SetField) -> Self {
        self.location.field = Some(field);
        self
    }

    /// The problem breaking `rule`.
    pub fn by(mut self, rule: impl Into<String>) -> Self {
        self.rule = Some(rule.into());
        self
    }
}

/// Every problem from `from` on without a field of its own at `field`: a stretch of the
/// validation that rules on one part of the set.
pub(in crate::format) fn locate(problems: &mut [Problem], from: usize, field: SetField) {
    for problem in problems.iter_mut().skip(from) {
        problem.location.field.get_or_insert(field);
    }
}

pub(super) fn problem(kind: ProblemKind, message: String) -> Option<Problem> {
    Some(Problem::new(kind, message))
}
