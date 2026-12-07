//! What an observer sees of a battle (DESIGN.md §47.0 items 8, 9 and 11, §47.5 items 2-4): a
//! read-only view that borrows the battle — no copy of its state is made — and shows an
//! observer what it knows. A player knows their own side in full; of the other side, and a
//! spectator of both, what is public. The battle as it is, hidden things and all, is
//! `BattleEngine::omniscient_view`'s, for trusted hosts, research and AI alone.
//!
//! Of the other side a view knows what is always public, as the observer saw it (Showdown's
//! per-side protocol, §47.0 item 9; compared with @pkmn/client's, `tests/support/views.rs`): who
//! stands where, as it appears (an Illusion's disguise; a forme its details hide as its base
//! species); the members seen on the field — a member off it as it was last seen, before a heal
//! it took unseen as it left (`state::Knowledge`); level, gender, HP as the format shares it,
//! status, stat stages, a faint, Terastallization. Its item, ability, moves and volatiles are what
//! the battle has shown (`state::Knowledge`, §47.0 items 11-13). A team preview showed every
//! member each side brought, and an open team sheet more (`SideView::previewed`, §47.0 item 14).

mod battle;
mod field;
mod names;
mod observer;
mod pokemon;
mod preview;
mod side;

pub use battle::BattleView;
pub use field::FieldView;
pub use names::Names;
pub use observer::{Observer, Seen};
pub use pokemon::{Hp, MovesView, PokemonView, RevealedMove, VolatilesView};
pub use preview::PreviewedView;
pub use side::SideView;

pub(crate) use observer::Eye;
pub(crate) use pokemon::shared_hp;
