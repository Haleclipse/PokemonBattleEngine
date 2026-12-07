//! The priority an ability or item adds: a fractional one (Quick Claw, Stall) and a boost
//! (Prankster, Gale Wings, Triage).

/// Where an ability or item moves its holder's move inside its priority bracket (Showdown
/// `onFractionalPriority`, DESIGN.md §12.4): the fixed shifts apply first, then the chances in
/// handler order (Quick Draw at −1, Quick Claw at −2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FractionalPriority {
    /// Stall (−0.1, and in Gen 4 only while nothing has lowered it yet), Lagging Tail and Full
    /// Incense (`ActionOrderRules::delay_item_tenths`): last in the bracket.
    Delay,
    /// Quick Claw (Gen 4+): first in the bracket on a 1-in-5 chance, rolled only while nothing
    /// has raised it yet.
    QuickClaw,
    /// Quick Draw: first in the bracket on a 3-in-10 chance, damaging moves only.
    QuickDraw,
    /// Mycelium Might (`onFractionalPriorityPriority` −1, after Lagging Tail and Stall, before
    /// Quick Claw): a status move is last in its bracket (−0.1), and a Quick Claw stays
    /// quiet for it.
    DelayStatus,
}

/// An ability raising its holder's move priority (Showdown `onModifyPriority`, DESIGN.md §12.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PriorityBoost {
    /// Prankster (Gen 5+): +1 for a status move, which is then `pranksterBoosted` (from Gen 7
    /// a Dark-type foe is immune to it).
    Prankster,
    /// Gale Wings (Gen 6+): +1 for a Flying move — from Gen 7 only at full HP
    /// (`ActionOrderRules::gale_wings_full_hp`).
    GaleWings,
    /// Triage (Gen 7+): +3 for a healing move (`heal` flag).
    Triage,
}
