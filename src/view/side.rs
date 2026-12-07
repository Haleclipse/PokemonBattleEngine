//! `SideView`: a side as an observer sees it.

use crate::engine::BattleEngine;
use crate::ids::{PositionId, SideId};
use crate::state::SideConditionKind;

use super::battle::BattleView;
use super::pokemon::PokemonView;
use super::preview::PreviewedView;

/// One side, as the view's observer sees it.
#[derive(Clone, Copy)]
pub struct SideView<'a> {
    pub(super) view: BattleView<'a>,
    pub(super) side: SideId,
}

impl<'a> SideView<'a> {
    pub fn id(&self) -> SideId {
        self.side
    }

    /// The side's positions on the field, in order, with what stands at each.
    pub fn active(&self) -> impl Iterator<Item = (PositionId, Option<PokemonView<'a>>)> + 'a {
        let view = self.view;
        let side = self.side;
        let topology = view.engine.rules().topology();
        topology
            .positions()
            .iter()
            .filter(move |position| position.side == side)
            .map(move |position| {
                let state = view.engine.state();
                let standing = state
                    .pokemon_at_position(position.id, topology)
                    .and_then(|id| state.pokemon(id))
                    .map(|pokemon| view.pokemon(pokemon));
                (position.id, standing)
            })
    }

    /// The team in its order: all of it for an observer that knows the side; else the members
    /// it has seen on the field (`Knowledge`: an Illusion's disguise, not its holder) — never the
    /// rest, not even after a team preview, which shows what a side brought and not what it
    /// picked. A member seen on the field now is the one standing there as it (itself, or a
    /// holder disguised as it); one off it, the way it was last seen.
    pub fn team(&self) -> impl Iterator<Item = PokemonView<'a>> + 'a {
        let view = self.view;
        let state = view.engine.state();
        let known = view.eye.knows(self.side);
        let side = state.side(self.side);
        side.team
            .iter()
            .filter_map(move |id| state.pokemon(*id))
            .filter(move |member| known || view.engine.has_appeared(member.id()))
            .map(move |member| {
                if known {
                    view.pokemon(member)
                } else {
                    view.seen_member(member)
                }
            })
    }

    /// The members a team preview showed the side brought (DESIGN.md §47.0 item 14), picked or
    /// not, in the order registered: as the observer knows them — everything to one that knows
    /// the side; else what the preview showed (`PreviewedView`). None without a team preview.
    /// A member's own entry in `team` once it has come in is another matter: what an open team
    /// sheet showed of it is known there too, what the preview alone showed is not.
    pub fn previewed(&self) -> impl Iterator<Item = PreviewedView<'a>> + 'a {
        let known = self.view.eye.knows(self.side);
        let engine: &'a BattleEngine = self.view.engine;
        let side = self.side;
        engine
            .state()
            .knowledge
            .team_preview()
            .into_iter()
            .flat_map(move |preview| preview.sides[side.index()].iter())
            .map(move |member| PreviewedView {
                sheet: if known { &member.known } else { &member.shown },
            })
    }

    /// The conditions on the side (Reflect, Spikes, Tailwind …): public.
    pub fn conditions(&self) -> impl Iterator<Item = SideConditionKind> + 'a {
        self.view
            .engine
            .state()
            .side(self.side)
            .conditions
            .entries()
            .iter()
            .map(|condition| condition.kind())
    }

    /// How many of its team have not fainted: public.
    pub fn pokemon_left(&self) -> usize {
        self.view
            .engine
            .state()
            .living_team_members(self.side)
            .len()
    }
}
