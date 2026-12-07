//! A trace event rendered for one observer (DESIGN.md §48.4.5): what the views show, by the same
//! rules — a Pokémon under the identity it shows the observer, an ability or item named where the
//! battle has shown it, a volatile where its generation shows it.

mod identity;
mod members;
mod noted;
mod reasons;
mod renderer;
mod sources;
mod volatiles;

pub(crate) use members::{own_member, preview_sheet};
pub(crate) use noted::noted;
pub(crate) use renderer::Renderer;
