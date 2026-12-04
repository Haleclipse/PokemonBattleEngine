//! A short list kept inline (DESIGN.md §48.5): the positions around a Pokémon, the Pokémon on
//! the field, a move's targets — a handful each, bounded by the battle's topology — without a
//! heap allocation every time one is asked for. It reads as the slice it holds (`Deref`), is
//! built as a `Vec` is (`push`, `extend`, `collect`) and iterates by value, so a caller reads it
//! as it read the `Vec` it replaces. More than `N` items is a bug, and panics.

use std::fmt;
use std::ops::{Deref, DerefMut};

use crate::ids::{PokemonId, PositionId};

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

impl InlineItem for u32 {
    const FILLER: Self = 0;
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

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn as_slice(&self) -> &[T] {
        self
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
