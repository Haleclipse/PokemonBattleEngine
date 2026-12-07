//! Who looks (`Observer`), what they may have seen of a thing (`Seen`), and the eye a view
//! reads with (`Eye`).

use crate::ids::SideId;

/// Who looks at a battle: a player, who sees their own side, or a spectator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Observer {
    Side(SideId),
    Spectator,
}

/// What an observer knows of something that may be hidden (DESIGN.md §47.0 item 11): its value,
/// that there is none (an item knocked off), or nothing yet — whether there is one included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen<T> {
    Known(T),
    KnownNone,
    Unknown,
}

impl<T> Seen<T> {
    /// What an observer that knows the truth sees.
    pub(crate) fn known(value: Option<T>) -> Self {
        match value {
            Some(value) => Self::Known(value),
            None => Self::KnownNone,
        }
    }
}

/// The eye a view looks with, and an event is rendered for (`events`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Eye {
    Observer(Observer),
    Omniscient,
}

impl Eye {
    /// Whether this eye sees everything of `side`.
    pub(crate) fn knows(self, side: SideId) -> bool {
        match self {
            Self::Observer(Observer::Side(own)) => own == side,
            Self::Observer(Observer::Spectator) => false,
            Self::Omniscient => true,
        }
    }
}
