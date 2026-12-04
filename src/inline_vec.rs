//! A short list kept inline (DESIGN.md §48.5): the positions around a Pokémon, the Pokémon on
//! the field, a move's targets — a handful each, bounded by the battle's topology — without a
//! heap allocation every time one is asked for; in the state, a list with a hard bound (a
//! Pokémon's four move slots, a side's team), so a clone copies it instead of allocating. It
//! reads as the slice it holds (`Deref`), is built and changed as a `Vec` is (`push`, `insert`,
//! `remove`, `retain`, `extend`, `collect`) and iterates by value, so a caller reads it as it read
//! the `Vec` it replaces. More than `N` items is a bug, and panics; a snapshot holding more is
//! refused. Serialized as the list it holds, so a snapshot's JSON is a `Vec`'s.

use std::fmt;
use std::ops::{Deref, DerefMut};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::ids::{MoveId, PokemonId, PositionId};

internal!(
    /// An item an [`InlineVec`] holds: a `Copy` value, and one to fill the places not in use
    /// (never read). Implemented for the stable API's ids, so the crate's own without
    /// `internals`.
    pub trait InlineItem: Copy {
        const FILLER: Self;
    }
);

impl InlineItem for PositionId {
    const FILLER: Self = PositionId::new_unchecked(0);
}

impl InlineItem for PokemonId {
    const FILLER: Self = PokemonId(0);
}

impl InlineItem for MoveId {
    const FILLER: Self = MoveId(0);
}

impl InlineItem for u16 {
    const FILLER: Self = 0;
}

impl InlineItem for u32 {
    const FILLER: Self = 0;
}

impl InlineItem for usize {
    const FILLER: Self = 0;
}

impl<T: Copy> InlineItem for Option<T> {
    const FILLER: Self = None;
}

impl<A: InlineItem, B: InlineItem> InlineItem for (A, B) {
    const FILLER: Self = (A::FILLER, B::FILLER);
}

internal!(
    /// Up to `N` items, inline.
    #[derive(Clone, Copy)]
    pub struct InlineVec<T: InlineItem, const N: usize> {
        items: [T; N],
        len: usize,
    }
);

impl<T: InlineItem, const N: usize> InlineVec<T, N> {
    pub const fn new() -> Self {
        Self {
            items: [T::FILLER; N],
            len: 0,
        }
    }

    pub fn push(&mut self, item: T) {
        assert!(self.len < N, "an InlineVec holds at most {N} items");
        self.items[self.len] = item;
        self.len += 1;
    }

    /// `len` copies of `item`, as `vec![item; len]`.
    pub fn repeated(item: T, len: usize) -> Self {
        std::iter::repeat_n(item, len).collect()
    }

    pub fn insert(&mut self, index: usize, item: T) {
        assert!(
            index <= self.len,
            "insertion index {index} past the length {}",
            self.len
        );
        self.push(item);
        self[index..].rotate_right(1);
    }

    pub fn remove(&mut self, index: usize) -> T {
        assert!(
            index < self.len,
            "removal index {index} past the length {}",
            self.len
        );
        let item = self.items[index];
        self[index..].rotate_left(1);
        self.len -= 1;
        item
    }

    pub fn pop(&mut self) -> Option<T> {
        let item = self.last().copied()?;
        self.len -= 1;
        Some(item)
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&T) -> bool) {
        let mut kept = 0;
        for index in 0..self.len {
            let item = self.items[index];
            if keep(&item) {
                self.items[kept] = item;
                kept += 1;
            }
        }
        self.len = kept;
    }

    pub fn truncate(&mut self, len: usize) {
        self.len = self.len.min(len);
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn as_slice(&self) -> &[T] {
        self
    }
}

/// `vec![…].into()`: a list built as a `Vec` (a test's, a constructor's argument).
impl<T: InlineItem, const N: usize> From<Vec<T>> for InlineVec<T, N> {
    fn from(items: Vec<T>) -> Self {
        items.into_iter().collect()
    }
}

/// `[a, b].into()`, as `vec![a, b]`.
impl<T: InlineItem, const N: usize, const M: usize> From<[T; M]> for InlineVec<T, N> {
    fn from(items: [T; M]) -> Self {
        items.into_iter().collect()
    }
}

impl<T: InlineItem, const N: usize> Default for InlineVec<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: InlineItem, const N: usize> Deref for InlineVec<T, N> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.items[..self.len]
    }
}

impl<T: InlineItem, const N: usize> DerefMut for InlineVec<T, N> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.items[..self.len]
    }
}

impl<T: InlineItem + fmt::Debug, const N: usize> fmt::Debug for InlineVec<T, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl<T: InlineItem + PartialEq, const N: usize> PartialEq for InlineVec<T, N> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl<T: InlineItem + Eq, const N: usize> Eq for InlineVec<T, N> {}

impl<T: InlineItem + PartialEq, const N: usize> PartialEq<Vec<T>> for InlineVec<T, N> {
    fn eq(&self, other: &Vec<T>) -> bool {
        **self == **other
    }
}

/// As the list it holds: a snapshot's JSON is the `Vec`'s it replaces.
impl<T: InlineItem + Serialize, const N: usize> Serialize for InlineVec<T, N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.as_slice().serialize(serializer)
    }
}

impl<'de, T: InlineItem + Deserialize<'de>, const N: usize> Deserialize<'de> for InlineVec<T, N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::bounded(Vec::<T>::deserialize(deserializer)?)
    }
}

impl<T: InlineItem, const N: usize> InlineVec<T, N> {
    /// The list read from a snapshot: more than `N` items is refused, not a panic.
    pub(crate) fn bounded<E: serde::de::Error>(items: Vec<T>) -> Result<Self, E> {
        if items.len() > N {
            return Err(E::invalid_length(
                items.len(),
                &format!("at most {N} items").as_str(),
            ));
        }
        Ok(items.into_iter().collect())
    }
}

impl<T: InlineItem, const N: usize> Extend<T> for InlineVec<T, N> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, items: I) {
        for item in items {
            self.push(item);
        }
    }
}

impl<T: InlineItem, const N: usize> FromIterator<T> for InlineVec<T, N> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self {
        let mut list = Self::new();
        list.extend(items);
        list
    }
}

impl<'a, T: InlineItem, const N: usize> IntoIterator for &'a InlineVec<T, N> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<T: InlineItem, const N: usize> IntoIterator for InlineVec<T, N> {
    type Item = T;
    type IntoIter = IntoIter<T, N>;

    fn into_iter(self) -> Self::IntoIter {
        IntoIter {
            list: self,
            next: 0,
        }
    }
}

internal!(
    /// An [`InlineVec`]'s items by value, in order.
    #[derive(Clone)]
    pub struct IntoIter<T: InlineItem, const N: usize> {
        list: InlineVec<T, N>,
        next: usize,
    }
);

impl<T: InlineItem, const N: usize> Iterator for IntoIter<T, N> {
    type Item = T;

    fn next(&mut self) -> Option<T> {
        let item = self.list.get(self.next).copied();
        self.next += usize::from(item.is_some());
        item
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.list.len - self.next;
        (left, Some(left))
    }
}

impl<T: InlineItem, const N: usize> DoubleEndedIterator for IntoIter<T, N> {
    fn next_back(&mut self) -> Option<T> {
        if self.list.len == self.next {
            return None;
        }
        self.list.len -= 1;
        Some(self.list.items[self.list.len])
    }
}

impl<T: InlineItem, const N: usize> ExactSizeIterator for IntoIter<T, N> {}

#[cfg(test)]
mod tests {
    use super::InlineVec;

    #[test]
    fn it_changes_as_a_vec_does() {
        let mut list: InlineVec<u32, 6> = [1, 2, 3].into();
        let mut vec = vec![1, 2, 3];
        list.insert(1, 9);
        vec.insert(1, 9);
        list.insert(4, 7);
        vec.insert(4, 7);
        assert_eq!(list, vec);
        assert_eq!(list.remove(0), vec.remove(0));
        list.retain(|item| item % 2 == 1);
        vec.retain(|item| item % 2 == 1);
        assert_eq!(list, vec);
        assert_eq!(list.pop(), vec.pop());
        list.truncate(1);
        vec.truncate(1);
        assert_eq!(list, vec);
        assert_eq!(InlineVec::<u32, 3>::repeated(5, 2), vec![5, 5]);
    }

    #[test]
    fn a_snapshot_reads_it_as_a_list_within_its_bound() {
        let list: InlineVec<u32, 2> = serde_json::from_str("[4,5]").expect("two fit");
        assert_eq!(serde_json::to_string(&list).expect("written"), "[4,5]");
        assert!(serde_json::from_str::<InlineVec<u32, 2>>("[4,5,6]").is_err());
    }
}
