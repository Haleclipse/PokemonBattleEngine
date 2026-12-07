//! The moves the fold has seen a member use or show, and those it knows the member has.

use pokemon_battle_engine::events::PokemonAt;
use pokemon_battle_engine::ids::{MoveId, PokemonId};

use crate::support::fold::fold_model::Fold;
use crate::support::fold::member::{Member, MoveRecord};

impl Fold {
    /// Adds `uses` to the record of `move_id` seen as `shown`'s during `stay`.
    fn bump(&mut self, shown: PokemonId, stay: Option<u32>, move_id: MoveId, uses: u16) {
        match self.moves.iter_mut().find(|record| {
            record.shown == shown && record.stay == stay && record.move_id == move_id
        }) {
            Some(record) => record.uses = record.uses.saturating_add(uses),
            None => self.moves.push(MoveRecord {
                shown,
                stay,
                move_id,
                uses,
            }),
        }
    }

    /// The Pokémon an event names showed `move_id` as one it has, `uses` of it by its own action
    /// (`Knowledge::note_move`): one it took by Transform is its target's too.
    pub(super) fn note(&mut self, named: PokemonAt, move_id: MoveId, uses: u16) {
        let Some(member) = self.member(named) else {
            return;
        };
        if let Some((into, taken)) = &mut member.transformed {
            let into = *into;
            match taken.iter_mut().find(|(id, _)| *id == move_id) {
                Some((_, seen)) => *seen = seen.saturating_add(uses),
                None => taken.push((move_id, uses)),
            }
            self.bump(into, None, move_id, 0);
            return;
        }
        if let Some((mimicked, seen)) = &mut member.mimicked
            && *mimicked == move_id
        {
            *seen = seen.saturating_add(uses);
            return;
        }
        let (shown, stay) = (member.id, member.stay);
        self.bump(shown, Some(stay), move_id, uses);
    }

    /// The moves seen as `shown`'s own, each once in the order first seen, with their uses.
    pub(super) fn distinct(&self, shown: PokemonId) -> Vec<(MoveId, u16)> {
        let mut moves: Vec<(MoveId, u16)> = Vec::new();
        for record in self.moves.iter().filter(|record| record.shown == shown) {
            match moves.iter_mut().find(|(id, _)| *id == record.move_id) {
                Some((_, uses)) => *uses = uses.saturating_add(record.uses),
                None => moves.push((record.move_id, record.uses)),
            }
        }
        moves
    }

    /// The moves the observer knows `member` has (`Knowledge::moves_seen`): transformed, its
    /// target's known ones with its own uses, then the ones it used no one had shown; Mimic's copy
    /// in Mimic's place.
    pub(super) fn moves_seen(&self, member: &Member) -> Vec<(MoveId, u16)> {
        // Transformed into one of the observer's own: the moves it took, as its slots are — a
        // move Mimic copied in Mimic's — each with its uses since (`Knowledge::observed_uses`).
        if let (Some(took), Some((_, taken))) = (&member.took, &member.transformed) {
            return took
                .iter()
                .map(|&move_id| {
                    let move_id = match member.mimicked {
                        Some((mimicked, _)) if move_id == MoveId::MIMIC => mimicked,
                        _ => move_id,
                    };
                    let uses = taken
                        .iter()
                        .find(|(id, _)| *id == move_id)
                        .map_or(0, |(_, uses)| *uses);
                    (move_id, uses)
                })
                .collect();
        }
        let owner = member
            .transformed
            .as_ref()
            .map_or(member.id, |(into, _)| *into);
        let listed = self.distinct(owner);
        let mut seen: Vec<(MoveId, u16)> = Vec::new();
        for &(move_id, uses) in &listed {
            seen.push(match (&member.transformed, member.mimicked) {
                (Some((_, taken)), _) => (
                    move_id,
                    taken
                        .iter()
                        .find(|(id, _)| *id == move_id)
                        .map_or(0, |(_, uses)| *uses),
                ),
                (None, Some(mimicked)) if move_id == MoveId::MIMIC => mimicked,
                _ => (move_id, uses),
            });
        }
        match (&member.transformed, member.mimicked) {
            (Some((_, taken)), _) => {
                for &(move_id, uses) in taken {
                    if !listed.iter().any(|(id, _)| *id == move_id) {
                        seen.push((move_id, uses));
                    }
                }
            }
            (None, Some(mimicked)) if !listed.iter().any(|(id, _)| *id == MoveId::MIMIC) => {
                seen.push(mimicked);
            }
            _ => {}
        }
        // Then those the observer's own took from it by Transform — Mimic's copy standing in
        // Mimic's place.
        for &(from, move_id) in &self.copied {
            let replaced = move_id == MoveId::MIMIC && member.mimicked.is_some();
            if from == owner && !replaced && !seen.iter().any(|(id, _)| *id == move_id) {
                seen.push((move_id, 0));
            }
        }
        seen
    }
}
