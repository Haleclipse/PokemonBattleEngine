//! `RuleError`: why a battle's rules could not be resolved.

use crate::spec::{BattleMode, Generation};

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum RuleError {
    /// `RulesResolver::resolve` knows `custom` only; a real format's switches come from the
    /// pre-battle session (`RulesResolver::resolve_format`).
    UnknownFormat(String),
    GenerationMismatch {
        requested: Generation,
        required: Generation,
    },
    ModeMismatch {
        requested: BattleMode,
        required: BattleMode,
    },
    /// A mode the generation never had: double battles begin in Gen 3, on the cartridges and in
    /// Pokémon Showdown alike, so the engine has nothing to check a Gen 1-2 double battle against
    /// and refuses it rather than run an unverified extrapolation.
    ModeUnavailable {
        generation: Generation,
        mode: BattleMode,
    },
}
