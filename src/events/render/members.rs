//! A team's members as their side knows them, and a sheet as the preview showed it.

use crate::engine;
use crate::events::battle_event::{Details, OwnMember, PreviewSheet, VolatileKinds};
use crate::rules::ResolvedRules;
use crate::state::{BattleState, MemberSheet, PokemonState, Stat, VolatileSet};
use crate::view::{Hp, Seen};

/// A member of a team as its side knows it, in `state` as it stands.
pub(crate) fn own_member(
    state: &BattleState,
    rules: &ResolvedRules,
    pokemon: &PokemonState,
) -> OwnMember {
    let mut moves = [None; 4];
    for (slot, known) in pokemon.move_slots().iter().take(4).enumerate() {
        moves[slot] = Some((known.move_id, known.pp, known.max_pp));
    }
    let at = state.active_position(pokemon.id(), &rules.topology);
    let mut volatiles = VolatileSet::default();
    for volatile in pokemon.volatiles.entries() {
        volatiles.insert(volatile.kind());
    }
    OwnMember {
        pokemon: pokemon.id(),
        at,
        details: Details {
            species: engine::species_of(pokemon),
            level: pokemon.level,
            gender: pokemon.gender,
            hp: Hp::Exact {
                hp: pokemon.hp,
                max: pokemon.max_hp,
            },
            status: pokemon
                .status
                .as_ref()
                .filter(|_| !pokemon.is_fainted())
                .map(|status| status.kind),
            terastallized: pokemon.terastallized,
        },
        fainted: pokemon.is_fainted(),
        item: pokemon.held_item,
        ability: pokemon.battle_ability(),
        moves,
        stages: if at.is_some() {
            STAGES.map(|stat| pokemon.stages.get(stat))
        } else {
            [0; 7]
        },
        volatiles: VolatileKinds(volatiles),
    }
}

/// The stat stages a member's state lists, in order.
const STAGES: [Stat; 7] = [
    Stat::Attack,
    Stat::Defense,
    Stat::SpecialAttack,
    Stat::SpecialDefense,
    Stat::Speed,
    Stat::Accuracy,
    Stat::Evasion,
];

/// A member's sheet as the preview showed it (`PreviewedView`'s reading).
pub(crate) fn preview_sheet(sheet: &MemberSheet) -> PreviewSheet {
    // A sheet's, not a battling Pokémon's (`PreviewedView::ability`).
    let MemberSheet {
        ability: sheet_ability,
        ..
    } = *sheet;
    let mut moves = [None; 4];
    for (slot, move_id) in sheet.moves.iter().flatten().take(4).enumerate() {
        moves[slot] = Some(*move_id);
    }
    PreviewSheet {
        species: sheet.species,
        forme_hidden: sheet.forme_hidden,
        level: sheet.level,
        gender: sheet.gender,
        item: sheet.item.map_or(Seen::Unknown, Seen::known),
        ability: sheet_ability.map_or(Seen::Unknown, Seen::Known),
        moves: sheet.moves.as_ref().map(|_| moves),
        tera_type: sheet.tera_type.map_or(Seen::Unknown, Seen::known),
    }
}
