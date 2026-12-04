//! The list of a Pokémon's volatile conditions, with the set of their kinds alongside (DESIGN.md
//! §48.5): `VolatileState::contains` is a bit test instead of a scan. The list reads and changes
//! as the `Vec` it was did (`iter`, `iter_mut`, `push`, `remove`, `retain`, `clear`); what can add
//! or drop an entry goes through here and keeps the set — no trait hands the list out, so no
//! condition's type is reachable from the stable API through it. A change in place may touch an entry's
//! fields, never turn it into another kind — debug builds check the set at every question.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{VolatileCondition, VolatileConditionKind, VolatileSet};

internal!(
    /// The entries and their kinds.
    #[derive(Clone, Default)]
    pub struct Entries {
        list: Vec<VolatileCondition>,
        /// The kinds of `list`'s entries.
        kinds: VolatileSet,
    }
);

impl Entries {
    pub fn push(&mut self, entry: VolatileCondition) {
        self.kinds.insert(entry.kind());
        self.list.push(entry);
    }

    pub fn remove(&mut self, index: usize) -> VolatileCondition {
        let entry = self.list.remove(index);
        self.resync();
        entry
    }

    pub fn retain(&mut self, keep: impl FnMut(&VolatileCondition) -> bool) {
        self.list.retain(keep);
        self.resync();
    }

    pub fn clear(&mut self) {
        self.list.clear();
        self.kinds = VolatileSet::default();
    }

    pub fn as_slice(&self) -> &[VolatileCondition] {
        &self.list
    }

    pub fn iter(&self) -> std::slice::Iter<'_, VolatileCondition> {
        self.list.iter()
    }

    /// The entries in place: their fields, never their kinds (`has_kind` checks it in debug
    /// builds).
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, VolatileCondition> {
        self.list.iter_mut()
    }

    /// The entry at `index`, in place: its fields, never its kind.
    pub fn entry_mut(&mut self, index: usize) -> &mut VolatileCondition {
        &mut self.list[index]
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// Whether an entry of `kind` is listed.
    pub fn has_kind(&self, kind: VolatileConditionKind) -> bool {
        debug_assert_eq!(self.kinds, self.worked_out(), "the kinds left out of step");
        self.kinds.contains(kind)
    }

    fn resync(&mut self) {
        self.kinds = self.worked_out();
    }

    fn worked_out(&self) -> VolatileSet {
        self.list.iter().map(|entry| entry.kind()).collect()
    }
}

/// As the list it is: the state's `Debug`, which the self-diff digests, is the same.
impl fmt::Debug for Entries {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.list, f)
    }
}

impl PartialEq for Entries {
    fn eq(&self, other: &Self) -> bool {
        self.list == other.list
    }
}

impl Eq for Entries {}

/// As the list it is: a snapshot's JSON is the same.
impl Serialize for Entries {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.list.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Entries {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let list = Vec::<VolatileCondition>::deserialize(deserializer)?;
        let mut entries = Self {
            list,
            kinds: VolatileSet::default(),
        };
        entries.resync();
        Ok(entries)
    }
}
