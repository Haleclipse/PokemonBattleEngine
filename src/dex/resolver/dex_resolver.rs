//! `DexResolver`: a generation's dex built from its snapshot.

use crate::data;
use crate::dex::hash;
use crate::dex::resolved::ResolvedDex;
use crate::ids::ItemId;
use crate::rules::GenerationRules;
use crate::spec::Generation;

use super::{abilities, items, moves, species};

pub struct DexResolver;

impl DexResolver {
    pub fn empty(generation: Generation) -> ResolvedDex {
        ResolvedDex::new(generation, Vec::new(), Vec::new())
    }

    /// The generation's full dex, built from the committed `@pkmn/data` snapshot. Every move,
    /// ability and item is classified as implemented / unsupported against the behavior
    /// tables, so the dex never pretends to support behaviour the engine lacks.
    pub fn resolve(generation: Generation) -> ResolvedDex {
        let snapshot = data::snapshot(generation);
        let fingerprint = format!(
            "dex:{}:{}:gen{}:{:016x}",
            snapshot.provenance.engine,
            snapshot.provenance.version,
            snapshot.generation,
            hash::fnv1a64(data::raw(generation).as_bytes())
        );

        let abilities = abilities::resolve_abilities(snapshot);
        let items = items::resolve_items(snapshot);
        let species = species::resolve_species(snapshot, &abilities);

        // The gimmicks the generation has decide which of their move data the dex resolves
        // (DESIGN.md §44.1).
        let capabilities = GenerationRules::for_generation(generation).capabilities;
        // A Z-Move names its crystal by the item's Showdown id, so the moves are resolved with
        // the generation's item ids at hand (DESIGN.md §44.4).
        let item_ids: std::collections::BTreeMap<String, ItemId> = snapshot
            .items
            .iter()
            .map(|item| (item.id.clone(), ItemId(item.eid)))
            .collect();
        let moves = snapshot
            .moves
            .iter()
            .filter_map(|snapshot| moves::resolve_move(snapshot, &capabilities, &item_ids))
            .collect::<Vec<_>>();

        ResolvedDex::assemble(generation, fingerprint, moves, abilities, items, species)
    }

    /// `resolve`'s dex, built once per generation and shared (DESIGN.md §48.5): the dex is
    /// immutable and the committed snapshot its only input, so every format of a generation —
    /// every session of it — reads the one copy.
    pub fn shared(generation: Generation) -> std::sync::Arc<ResolvedDex> {
        static SHARED: [std::sync::OnceLock<std::sync::Arc<ResolvedDex>>; 9] =
            [const { std::sync::OnceLock::new() }; 9];
        SHARED[usize::from(generation.number() - 1)]
            .get_or_init(|| std::sync::Arc::new(Self::resolve(generation)))
            .clone()
    }

    /// Alias kept for existing tests and examples. Not a hand-written sample any more: it is
    /// the full snapshot-backed dex.
    pub fn demo(generation: Generation) -> ResolvedDex {
        Self::resolve(generation)
    }
}
