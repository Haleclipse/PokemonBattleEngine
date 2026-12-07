//! The fold against the engine's view: the fields each compares, and the differences.

use std::collections::BTreeSet;

use pokemon_battle_engine::events::{EventRecord, PreviewSheet};
use pokemon_battle_engine::ids::{MoveId, PokemonId, SideId};
use pokemon_battle_engine::state::BattlePhase;
use pokemon_battle_engine::view::{BattleView, Observer, PokemonView, Seen};

use crate::support::fold::fold_model::Fold;
use crate::support::fold::member::{Member, STATS, key};
use crate::support::scenario::{Compiled, ReplayReport};

/// `pokemon`'s fields as the view shows them and as `member` folded them; the stages are none
/// off the field.
fn member_fields(
    pokemon: &PokemonView<'_>,
    member: &Member,
    on_field: bool,
) -> [(&'static str, String, String); 12] {
    let stages: [i8; 7] = STATS.map(|stat| pokemon.boost(stat));
    let folded_stages = if on_field { member.stages } else { [0; 7] };
    [
        (
            "id",
            format!("{:?}", pokemon.id()),
            format!("{:?}", member.id),
        ),
        (
            "species",
            format!("{:?}", pokemon.species()),
            format!("{:?}", member.species),
        ),
        (
            "level",
            pokemon.level().to_string(),
            member.level.to_string(),
        ),
        (
            "gender",
            format!("{:?}", pokemon.gender()),
            format!("{:?}", member.gender),
        ),
        (
            "hp",
            format!("{:?}", pokemon.hp()),
            format!("{:?}", member.hp),
        ),
        (
            "fainted",
            pokemon.fainted().to_string(),
            member.fainted.to_string(),
        ),
        (
            "status",
            format!("{:?}", pokemon.status()),
            format!("{:?}", member.status),
        ),
        (
            "stages",
            format!("{stages:?}"),
            format!("{folded_stages:?}"),
        ),
        (
            "terastallized",
            format!("{:?}", pokemon.terastallized()),
            format!("{:?}", member.terastallized),
        ),
        (
            "item",
            format!("{:?}", pokemon.item()),
            format!(
                "{:?}",
                match member.beliefs.item {
                    Some(Some(item)) => Seen::Known(item),
                    Some(None) => Seen::KnownNone,
                    None => Seen::Unknown,
                }
            ),
        ),
        (
            "volatiles",
            {
                let mut seen: Vec<String> = pokemon.volatiles().iter().map(key).collect();
                seen.sort();
                format!("{seen:?}")
            },
            {
                let mut folded: Vec<String> = if on_field {
                    member.volatiles.iter().map(|(kind, _)| key(kind)).collect()
                } else {
                    Vec::new()
                };
                folded.sort();
                format!("{folded:?}")
            },
        ),
        (
            "ability",
            format!("{:?}", pokemon.ability()),
            format!(
                "{:?}",
                member
                    .beliefs
                    .shown_ability
                    .map_or(Seen::Unknown, Seen::Known)
            ),
        ),
    ]
}

/// `pokemon`'s moves as the view shows them and as `member` folded them: each with its
/// observed uses, and whether they are all its moves.
fn move_fields(fold: &Fold, pokemon: &PokemonView<'_>, member: &Member) -> (String, String) {
    let moves = pokemon.moves();
    // To its side: its slots, with their PP and the uses everyone saw.
    if let Some(slots) = &member.slots {
        let viewed: Vec<String> = moves
            .revealed()
            .map(|known| {
                format!(
                    "{:?} {:?} {}",
                    known.move_id(),
                    known.pp(),
                    known.observed_uses()
                )
            })
            .collect();
        let own = fold.distinct(member.id);
        let folded: Vec<String> = slots
            .iter()
            .map(|(move_id, pp, max)| {
                // Slot by slot (`Knowledge::observed_slot_uses`): transformed, the uses since; else
                // a move Mimic copied counts the copy's, in any slot it fills; else its own.
                let find = |moves: &[(MoveId, u16)]| {
                    moves
                        .iter()
                        .find(|(id, _)| id == move_id)
                        .map_or(0, |(_, uses)| *uses)
                };
                let uses = match (&member.transformed, member.mimicked) {
                    (Some((_, taken)), _) => find(taken),
                    (None, Some((mimicked, uses))) if mimicked == *move_id => uses,
                    _ => find(&own),
                };
                format!("{move_id:?} {:?} {uses}", Seen::Known((*pp, *max)))
            })
            .collect();
        return (
            format!("{viewed:?} complete={}", moves.complete()),
            format!("{folded:?} complete=true"),
        );
    }
    let viewed: Vec<(MoveId, u16)> = moves
        .revealed()
        .map(|known| (known.move_id(), known.observed_uses()))
        .collect();
    let folded = fold.moves_seen(member);
    let owner = member
        .transformed
        .as_ref()
        .map_or(member.id, |(into, _)| *into);
    let complete = member.took.is_some()
        || fold.sheets.contains(&owner)
        || fold.copied.iter().any(|(from, _)| *from == owner)
        || folded.len() >= 4;
    (
        format!("{viewed:?} complete={}", moves.complete()),
        format!("{folded:?} complete={complete}"),
    )
}

/// Where `fold` and `view` differ, each a path with the view's value and the fold's.
pub fn fold_diffs(fold: &Fold, view: &BattleView<'_>, at: &str) -> Vec<(String, String, String)> {
    let mut diffs = Vec::new();
    let mut differ = |path: String, viewed: String, folded: String| {
        if viewed != folded {
            diffs.push((path, viewed, folded));
        }
    };
    // A battle a rule ended at the turn's end counts the next, which no event starts.
    if view.phase() != BattlePhase::Finished {
        differ(
            format!("{at}.turn"),
            view.turn().to_string(),
            fold.turn.to_string(),
        );
    }
    for side in [SideId::P1, SideId::P2] {
        let at = format!("{at}.sides[{}]", side.index());
        let side_view = view.side(side);
        for (position, standing) in side_view.active() {
            let at = format!("{at}.active[{}]", position.index());
            let folded = fold.active.get(&position);
            differ(
                at.clone(),
                format!("{:?}", standing.map(|pokemon| pokemon.id())),
                format!("{:?}", folded.map(|member| member.id)),
            );
            if let (Some(pokemon), Some(member)) = (standing, folded) {
                // Two shown as one (an Illusion beside its disguise): the view keeps what either
                // showed of its ability and item by the id they share, the fold by position —
                // the observer cannot tell, and the events name both. So with the species: the
                // view shows the holder as its disguise is now, transformed or changed in forme
                // beside it; the fold, as each position showed itself.
                let twins = fold.twins.contains(&member.id);
                for (field, viewed, folded) in member_fields(&pokemon, member, true) {
                    if twins && matches!(field, "item" | "ability" | "species") {
                        continue;
                    }
                    differ(format!("{at}.{field}"), viewed, folded);
                }
                if !twins {
                    let (viewed, folded) = move_fields(fold, &pokemon, member);
                    differ(format!("{at}.moves"), viewed, folded);
                }
            }
        }
        let team: Vec<PokemonView<'_>> = side_view.team().collect();
        let viewed: BTreeSet<PokemonId> = team.iter().map(PokemonView::id).collect();
        let standing: BTreeSet<PokemonId> = fold
            .active
            .values()
            .filter(|member| member.side == side)
            .map(|member| member.id)
            .collect();
        let folded: BTreeSet<PokemonId> = fold
            .bench
            .values()
            .filter(|member| member.side == side)
            .map(|member| member.id)
            .chain(standing.iter().copied())
            .collect();
        differ(
            format!("{at}.team"),
            format!("{viewed:?}"),
            format!("{folded:?}"),
        );
        // Off the field, as last seen (one on it is its position's).
        for pokemon in &team {
            if standing.contains(&pokemon.id()) {
                continue;
            }
            let Some(member) = fold.bench.get(&pokemon.id()) else {
                continue;
            };
            let at = format!("{at}.{:?}", pokemon.id());
            // Off the field as on it, two shown as one: what either showed of its ability, item
            // and species is as ambiguous to the fold as to the observer.
            let twins = fold.twins.contains(&member.id);
            for (field, viewed, folded) in member_fields(pokemon, member, false) {
                if twins && matches!(field, "item" | "ability" | "species") {
                    continue;
                }
                differ(format!("{at}.{field}"), viewed, folded);
            }
            if !twins {
                let (viewed, folded) = move_fields(fold, pokemon, member);
                differ(format!("{at}.moves"), viewed, folded);
            }
        }
        let fainted = fold.fainted[side.index()];
        let left =
            fold.team_size[side.index()].map(|size| usize::from(size).saturating_sub(fainted));
        differ(
            format!("{at}.pokemon_left"),
            format!("{:?}", Some(side_view.pokemon_left())),
            format!("{left:?}"),
        );
        let previewed: Vec<String> = side_view
            .previewed()
            .map(|sheet| {
                format!(
                    "{:?} {} {} {:?} {:?} {:?} {:?} {:?}",
                    sheet.species(),
                    sheet.forme_hidden(),
                    sheet.level(),
                    sheet.gender(),
                    sheet.item(),
                    sheet.ability(),
                    sheet.moves(),
                    sheet.tera_type()
                )
            })
            .collect();
        let folded_previewed: Vec<String> = fold.previewed[side.index()]
            .iter()
            .map(|sheet| {
                let PreviewSheet {
                    species,
                    forme_hidden,
                    level,
                    gender,
                    item,
                    ability,
                    moves,
                    tera_type,
                    ..
                } = *sheet;
                let moves: Option<Vec<_>> =
                    moves.map(|moves| moves.into_iter().flatten().collect());
                format!(
                    "{species:?} {forme_hidden} {level} {gender:?} {item:?} {ability:?} {:?} \
                     {tera_type:?}",
                    moves.as_deref(),
                )
            })
            .collect();
        differ(
            format!("{at}.previewed"),
            format!("{previewed:?}"),
            format!("{folded_previewed:?}"),
        );
        let conditions: BTreeSet<String> = side_view.conditions().map(key).collect();
        differ(
            format!("{at}.conditions"),
            format!("{conditions:?}"),
            format!("{:?}", fold.side_conditions[side.index()]),
        );
    }
    let field = view.field();
    differ(
        format!("{at}.field.weather"),
        format!("{:?}", field.weather()),
        format!("{:?}", fold.weather),
    );
    differ(
        format!("{at}.field.terrain"),
        format!("{:?}", field.terrain()),
        format!("{:?}", fold.terrain),
    );
    let conditions: BTreeSet<String> = field.conditions().map(key).collect();
    differ(
        format!("{at}.field.conditions"),
        format!("{conditions:?}"),
        format!("{:?}", fold.field),
    );
    diffs
}

/// Folds a replay's public events so far for each observer — the players and a spectator — and
/// compares the fold with the view.
pub(crate) fn compare_folds(report: &mut ReplayReport, checkpoint: &str, compiled: &Compiled) {
    let records: Vec<&EventRecord> = compiled
        .events
        .iter()
        .map(|(_, record)| record)
        .chain(compiled.engine.events())
        .collect();
    for (name, observer) in [
        ("spectator", Observer::Spectator),
        ("p1", Observer::Side(SideId::P1)),
        ("p2", Observer::Side(SideId::P2)),
    ] {
        let fold = Fold::of(observer, records.iter().copied());
        let view = compiled.engine.view(observer);
        let diffs = fold_diffs(&fold, &view, &format!("fold.{name}"));
        // `FOLD_DEBUG`: the events an observer whose fold differs was given, to stderr.
        if !diffs.is_empty() && std::env::var_os("FOLD_DEBUG").is_some() {
            for record in &records {
                if let Some(event) = record.seen_by(observer) {
                    eprintln!("FOLD_DEBUG {name} {checkpoint} {event:?}");
                }
            }
        }
        for (path, viewed, folded) in diffs.into_iter().take(10) {
            report
                .divergences
                .push(format!("{checkpoint}: {path} view={viewed} fold={folded}"));
        }
    }
}
