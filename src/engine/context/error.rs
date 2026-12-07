//! `ConditionApplyError`: why a condition did not go on.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConditionApplyError {
    AlreadyActive,
    NotEnoughHp,
    InvalidTarget,
    /// The target is immune to the condition (Leech Seed on a Grass type) or protected from it
    /// (a foe's confusion under Safeguard).
    Immune,
    /// The move had nothing to do (Gen 6+ Defog, Court Change with no side condition).
    NothingToDo,
}
