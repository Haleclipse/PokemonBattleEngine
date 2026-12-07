//! A Pokémon's gender.

/// A Pokémon's gender (Showdown `gender`: `M`, `F`, or `''` for a genderless one).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Gender {
    Male,
    Female,
    Genderless,
}

impl Gender {
    /// One male and one female (Attract, Captivate, Cute Charm's infatuation).
    pub fn opposite(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Male, Self::Female) | (Self::Female, Self::Male)
        )
    }

    /// Both have a gender (Rivalry compares them only then).
    pub fn both_gendered(self, other: Self) -> bool {
        self != Self::Genderless && other != Self::Genderless
    }
}
