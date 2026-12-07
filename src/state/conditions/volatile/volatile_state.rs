//! `VolatileState`: the volatile conditions a Pokémon holds, and their core — what is there, what
//! goes, what passes on, the end of the turn's counting down.

use serde::{Deserialize, Serialize};

use super::kinds::{BideState, VolatileCondition, VolatileConditionKind};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolatileState {
    /// The conditions, their kinds kept alongside (`Entries`, DESIGN.md §48.5).
    pub(in crate::state::conditions) entries: super::entries::Entries,
}

/// The count of a timed condition (Showdown `duration`), the one `VolatileConditions::tick_timed`
/// decrements; `None` for one with no count.
fn timed_turns(entry: &mut VolatileCondition) -> Option<&mut u8> {
    match entry {
        VolatileCondition::Taunt { turns }
        | VolatileCondition::Encore { turns, .. }
        | VolatileCondition::Disable { turns, .. }
        | VolatileCondition::TwoTurnMove { turns, .. }
        | VolatileCondition::MustRecharge { turns: Some(turns) }
        | VolatileCondition::MicleBerry { turns: Some(turns) }
        | VolatileCondition::PartiallyTrapped { turns, .. }
        | VolatileCondition::Stall { turns, .. }
        | VolatileCondition::AllySwitch { turns, .. }
        | VolatileCondition::Yawn { turns, .. }
        | VolatileCondition::HealBlock { turns }
        | VolatileCondition::Embargo { turns }
        | VolatileCondition::MagnetRise { turns }
        | VolatileCondition::Telekinesis { turns }
        | VolatileCondition::SyrupBomb { turns, .. }
        | VolatileCondition::ThroatChop { turns }
        | VolatileCondition::LaserFocus { turns }
        | VolatileCondition::SureHit { turns }
        | VolatileCondition::MagicCoat { turns, .. }
        | VolatileCondition::Snatch { turns }
        | VolatileCondition::MeFirst { turns }
        | VolatileCondition::LockOn { turns, .. }
        | VolatileCondition::SkyDrop { turns, .. }
        | VolatileCondition::FuryCutter {
            turns: Some(turns), ..
        }
        | VolatileCondition::ChillyReception { turns }
        | VolatileCondition::PartialTrappingLock { turns, .. }
        | VolatileCondition::FakePartiallyTrapped { turns, .. }
        | VolatileCondition::FocusPunch { turns, .. }
        | VolatileCondition::BeakBlast { turns }
        | VolatileCondition::ShellTrap { turns, .. }
        | VolatileCondition::Counter { turns }
        | VolatileCondition::MirrorCoat { turns }
        | VolatileCondition::Rolling { turns, .. }
        | VolatileCondition::Bide(BideState {
            turns: Some(turns), ..
        }) => Some(turns),
        _ => None,
    }
}

impl VolatileState {
    pub fn entries(&self) -> &[VolatileCondition] {
        self.entries.as_slice()
    }

    pub fn contains(&self, kind: VolatileConditionKind) -> bool {
        self.entries.has_kind(kind)
    }

    /// Remaining turns of a timed condition (Taunt / Encore / Disable).
    pub fn turns_left(&self, kind: VolatileConditionKind) -> Option<u8> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::Taunt { turns } if kind == VolatileConditionKind::Taunt => {
                Some(*turns)
            }
            VolatileCondition::Encore { turns, .. } if kind == VolatileConditionKind::Encore => {
                Some(*turns)
            }
            VolatileCondition::Disable { turns, .. } if kind == VolatileConditionKind::Disable => {
                Some(*turns)
            }
            VolatileCondition::TwoTurnMove { turns, .. }
                if kind == VolatileConditionKind::TwoTurnMove =>
            {
                Some(*turns)
            }
            VolatileCondition::PartiallyTrapped { turns, .. }
                if kind == VolatileConditionKind::PartiallyTrapped =>
            {
                Some(*turns)
            }
            VolatileCondition::Stall { turns, .. } if kind == VolatileConditionKind::Stall => {
                Some(*turns)
            }
            VolatileCondition::PartialTrappingLock { turns, .. }
                if kind == VolatileConditionKind::PartialTrappingLock =>
            {
                Some(*turns)
            }
            VolatileCondition::FakePartiallyTrapped { turns, .. }
                if kind == VolatileConditionKind::FakePartiallyTrapped =>
            {
                Some(*turns)
            }
            _ => None,
        })
    }

    /// Showdown `duration--` in the residual schedule: returns the turns left, removing the
    /// condition when it reaches 0 (the caller traces the end).
    pub fn tick_timed(&mut self, kind: VolatileConditionKind) -> Option<u8> {
        let index = self.entries.iter().position(|entry| entry.kind() == kind)?;
        let turns = timed_turns(self.entries.entry_mut(index))?;
        *turns = turns.saturating_sub(1);
        let left = *turns;
        if left == 0 {
            self.entries.remove(index);
        }
        Some(left)
    }

    /// The turns a condition `tick_timed` counts down has left before its next `duration--`:
    /// 1 where the next residual ends it (R-M10-66).
    pub fn timed_turns_left(&self, kind: VolatileConditionKind) -> Option<u8> {
        let mut entry = *self.entries.iter().find(|entry| entry.kind() == kind)?;
        timed_turns(&mut entry).map(|turns| *turns)
    }

    pub fn remove(&mut self, kind: VolatileConditionKind) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.kind() != kind);
        before != self.entries.len()
    }

    /// Volatile state is cleared when a Pokémon leaves the active field.
    /// Baton Pass / Shed Tail (Showdown `copyVolatileFrom`): the entries `passed` lets through,
    /// as they stand (counts, turns, the Substitute's HP).
    pub fn passed_on(
        &self,
        passed: impl Fn(VolatileConditionKind) -> bool,
    ) -> Vec<VolatileCondition> {
        self.entries
            .iter()
            .copied()
            .filter(|entry| passed(entry.kind()))
            .collect()
    }

    /// The entries handed on by the Pokémon this one replaced.
    pub fn take_over(&mut self, entries: &[VolatileCondition]) {
        for entry in entries {
            self.remove(entry.kind());
            self.entries.push(*entry);
        }
    }

    pub fn clear_on_switch(&mut self) -> Vec<VolatileConditionKind> {
        let expired = self.entries.iter().map(|entry| entry.kind()).collect();
        self.entries.clear();
        expired
    }

    /// End-of-turn lifecycle for turn-scoped volatile conditions.
    pub fn expire_end_turn(&mut self, current_turn: u32) -> Vec<VolatileConditionKind> {
        let mut expired = Vec::new();
        self.entries.retain(|entry| {
            let should_expire = matches!(
                entry,
                VolatileCondition::Protect { started_turn, .. }
                    | VolatileCondition::Endure { started_turn }
                    if *started_turn <= current_turn
            ) || matches!(
                entry,
                VolatileCondition::Flinch { .. }
                    | VolatileCondition::FollowMe
                    | VolatileCondition::RagePowder
                    | VolatileCondition::Spotlight
                    | VolatileCondition::Pursuit { .. }
                    | VolatileCondition::HelpingHand { .. }
            );
            if should_expire {
                expired.push(entry.kind());
                false
            } else {
                true
            }
        });
        expired
    }

    /// The volatiles that only count down in the residual (Showdown's `duration`-only
    /// handlers, none with a residual order of its own), in the order they started: the ones
    /// `tick_timed` counts and the ones of a single turn (`expire_end_turn`). The volatiles with
    /// a residual of their own (Taunt, Perish Song …) are residual instances instead.
    pub fn counting_down(&self) -> Vec<VolatileConditionKind> {
        self.entries
            .iter()
            .filter(|entry| {
                matches!(
                    entry,
                    VolatileCondition::TwoTurnMove { .. }
                        | VolatileCondition::MustRecharge { turns: Some(_) }
                        | VolatileCondition::Stall { .. }
                        | VolatileCondition::AllySwitch { .. }
                        | VolatileCondition::SureHit { .. }
                        | VolatileCondition::MagicCoat { .. }
                        | VolatileCondition::Snatch { .. }
                        | VolatileCondition::MeFirst { .. }
                        | VolatileCondition::ChillyReception { .. }
                        | VolatileCondition::FocusPunch { .. }
                        | VolatileCondition::BeakBlast { .. }
                        | VolatileCondition::ShellTrap { .. }
                        | VolatileCondition::Counter { .. }
                        | VolatileCondition::MirrorCoat { .. }
                        | VolatileCondition::Rolling { .. }
                        | VolatileCondition::Rampage(_)
                        | VolatileCondition::LockOn { .. }
                        | VolatileCondition::SkyDrop { .. }
                        | VolatileCondition::FuryCutter { turns: Some(_), .. }
                        | VolatileCondition::Bide(BideState { turns: Some(_), .. })
                        | VolatileCondition::Protect { .. }
                        | VolatileCondition::Endure { .. }
                        | VolatileCondition::Flinch { .. }
                        | VolatileCondition::FollowMe
                        | VolatileCondition::RagePowder
                        | VolatileCondition::Spotlight
                        | VolatileCondition::Pursuit { .. }
                        | VolatileCondition::HelpingHand { .. }
                )
            })
            .map(|entry| entry.kind())
            .collect()
    }

    /// One residual count off `kind` (`counting_down`): `Some(true)` when it ran out and is
    /// gone, `Some(false)` while it goes on, `None` when the Pokémon does not have it.
    pub fn count_down(&mut self, kind: VolatileConditionKind) -> Option<bool> {
        let single_turn = matches!(
            kind,
            VolatileConditionKind::Protect
                | VolatileConditionKind::Endure
                | VolatileConditionKind::Flinch
                | VolatileConditionKind::FollowMe
                | VolatileConditionKind::RagePowder
                | VolatileConditionKind::Spotlight
                | VolatileConditionKind::Pursuit
                | VolatileConditionKind::HelpingHand
        );
        if single_turn {
            return self.remove(kind).then_some(true);
        }
        self.tick_timed(kind).map(|left| left == 0)
    }
}
