//! `Disclosure`: one thing an event shows the observers.

use crate::ids::{AbilityId, ItemId, MoveId, PokemonId, SpeciesId};
use crate::state::conditions::{VolatileConditionKind, VolatileSet};

use super::sightings::Sighting;

/// One thing an event shows everyone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disclosure {
    /// `pokemon` came onto the field, seen as `seen_as`: itself, or the disguise its Illusion
    /// shows (an Illusion broken, the holder is seen as itself).
    Appeared {
        pokemon: PokemonId,
        seen_as: PokemonId,
    },
    /// An Illusion broke where its holder stands: the holder is seen as itself (`Appeared` as
    /// itself), no longer as `disguise`, which showed `shown` as it dropped — what the observers
    /// keep of a disguise they never saw as itself (DESIGN.md §48.4.5, E3b).
    Unmasked {
        holder: PokemonId,
        disguise: PokemonId,
        shown: Sighting,
    },
    /// `pokemon` left the field, seen as `seen_as`, as it was.
    Left {
        pokemon: PokemonId,
        seen_as: PokemonId,
        sighting: Sighting,
    },
    /// The Pokémon fainted, in everyone's sight — as the one it is seen as (an Illusion's holder
    /// that faints in its disguise is seen as the disguise fainting) — and leaves the field, seen
    /// so as it fell.
    Fainted(PokemonId, Sighting),
    /// A fainted Pokémon off the field was seen brought back, as itself, so (Revival Blessing).
    Revived(PokemonId, Sighting),
    /// The Pokémon was seen cured of its status, as `seen_as` (the disguise an Illusion's holder
    /// went out in): one off the field so (Heal Bell, Aromatherapy, Natural Cure as it left).
    Cured {
        pokemon: PokemonId,
        seen_as: PokemonId,
    },
    /// The Pokémon was seen taking this species for good (`detailschange`): off the field so,
    /// Zero to Hero's as it leaves. `keeps_ability`: Disguise's or Ice Face's, the ability
    /// staying; another brings the forme's.
    FormeShown {
        pokemon: PokemonId,
        species: SpeciesId,
        keeps_ability: bool,
    },
    /// Its ability was named (`-ability`, `[from] ability: …`).
    AbilityShown(PokemonId, AbilityId),
    /// A forme for good gave it its ability, its own from then on (the forme shows it).
    OwnAbilityShown(PokemonId, AbilityId),
    /// Its ability changed, the new one not named by this (a Mega Evolution's, a Transform's):
    /// what was known of it is past.
    AbilityChanged(PokemonId),
    /// Its ability changed from `old` to `new`, both named (`-ability|p|new|old|[from] …`, a
    /// Gen 5+ Skill Swap's `-activate`).
    AbilityReplaced {
        pokemon: PokemonId,
        old: AbilityId,
        new: AbilityId,
    },
    /// Its item was named outright (`-item`: Frisk, Trick, a Harvest, an Air Balloon).
    ItemShown(PokemonId, ItemId),
    /// Its item was seen at work (`[from] item: …`: Leftovers, Life Orb). A berry's heal after
    /// it was eaten names the berry it no longer holds, which shows nothing new.
    ItemActed(PokemonId, ItemId),
    /// It was seen losing this item (`-enditem`: eaten, used up, knocked off, stolen).
    ItemLost(PokemonId, ItemId),
    /// It used this move of its own by its own action (DESIGN.md §47.0 item 13): not a call, nor
    /// a lock's later turn — one it took by Transform or Mimic included.
    MoveUsed(PokemonId, MoveId),
    /// A line named this move as one it has (a `cant`, Sleep Talk's call, Forewarn, Spite, a
    /// Leppa Berry …).
    MoveShown(PokemonId, MoveId),
    /// It transformed into `into`: its moves are that Pokémon's while it stays on the field. Its
    /// side sees the moves it took (`copied`) in its requests: all of `into`'s.
    Transformed {
        pokemon: PokemonId,
        into: PokemonId,
        copied: [Option<MoveId>; 4],
    },
    /// Mimic put `move_id` in its own place while the Pokémon stays on the field; Sketch, for
    /// good (`by`).
    MoveCopied {
        pokemon: PokemonId,
        move_id: MoveId,
        by: MoveId,
    },
    /// A volatile that shows itself started on the Pokémon (DESIGN.md §47.0 item 13).
    VolatileStarted(PokemonId, VolatileConditionKind),
    /// It ended.
    VolatileEnded(PokemonId, VolatileConditionKind),
    /// Baton Pass or Shed Tail handed on from `from`, which left, to `to` what it lets through
    /// (`kinds`): the observers hand on those of the kinds they saw on `from` — one whose end
    /// showed nothing too (Mean Look's `trapped` its trapper left, R-M10-41).
    VolatilesPassed {
        from: PokemonId,
        to: PokemonId,
        kinds: VolatileSet,
    },
    /// The Pokémon acted (a `move` line, a `cant`): the volatiles that last until it does are
    /// seen gone (`VolatileVisibility::until_it_acts`).
    Acted(PokemonId),
    /// The turn's end is over (`upkeep`): the volatiles of the turn are seen gone
    /// (`VolatileVisibility::for_the_turn`).
    TurnEnded,
    /// A line showed the Pokémon's HP (`-damage`, `-heal`, `-sethp`): one that has left the field
    /// is seen so — a heal its ability's end brings it on its way out (Neutralizing Gas ending,
    /// Hospitality), after what was seen as it left.
    HpShown(PokemonId, u16),
}
