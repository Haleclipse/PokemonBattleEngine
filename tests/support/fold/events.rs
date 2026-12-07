//! An event folded in: what it changes, and what it shows of abilities and items.

use pokemon_battle_engine::events::{
    BattleEvent, BlockReason, CantReason, Cause, FailReason, Lasts, OwnMember, PokemonAt,
};
use pokemon_battle_engine::ids::{AbilityId, ItemId, MoveId};
use pokemon_battle_engine::state::VolatileConditionKind;

use crate::support::fold::fold_model::Fold;
use crate::support::fold::member::{Beliefs, Member, STATS, fainted_hp, key};

/// The sources an event names.
fn causes(event: &BattleEvent) -> Vec<Cause> {
    let cause = match *event {
        BattleEvent::MoveUsed { called_by, .. } => called_by,
        BattleEvent::MoveRevealed { cause, .. }
        | BattleEvent::MoveReflected { cause, .. }
        | BattleEvent::MoveRedirected { cause, .. }
        | BattleEvent::PpChanged { cause, .. }
        | BattleEvent::StatusApplied { cause, .. }
        | BattleEvent::StatStageChanged { cause, .. }
        | BattleEvent::StatChangeBlocked { cause, .. }
        | BattleEvent::StatusBlocked { cause, .. }
        | BattleEvent::VolatileBlocked { cause, .. }
        | BattleEvent::TypesChanged { cause, .. }
        | BattleEvent::TypeAdded { cause, .. }
        | BattleEvent::Endured { cause, .. }
        | BattleEvent::DragBlocked { cause, .. }
        | BattleEvent::Transformed { cause, .. }
        | BattleEvent::FormeChanged { cause, .. }
        | BattleEvent::AbilityChanged { cause, .. }
        | BattleEvent::ItemShown { cause, .. }
        | BattleEvent::ItemGained { cause, .. }
        | BattleEvent::Damaged { cause, .. }
        | BattleEvent::Healed { cause, .. }
        | BattleEvent::HpSet { cause, .. } => cause,
        _ => None,
    };
    cause.into_iter().collect()
}

impl Fold {
    pub(super) fn apply(&mut self, event: &BattleEvent) {
        match *event {
            BattleEvent::Previewed { side, sheet } => self.previewed[side.index()].push(sheet),
            BattleEvent::TeamSize { side, size } => self.team_size[side.index()] = Some(size),
            // Its side's state of a member (at the start, at every request): all of it, as it is.
            BattleEvent::MemberState { side, member } => {
                let standing = self
                    .active
                    .values_mut()
                    .find(|known| known.side == side && known.id == member.pokemon);
                let off_field = standing.is_none();
                let known = match standing {
                    Some(known) => known,
                    None => self.bench.entry(member.pokemon).or_insert_with(|| {
                        Member::new(member.pokemon, side, &member.details, Beliefs::default())
                    }),
                };
                known.species = member.details.species;
                known.level = member.details.level;
                known.gender = member.details.gender;
                known.hp = member.details.hp;
                known.status = member.details.status;
                known.terastallized = member.details.terastallized;
                known.fainted = member.fainted;
                known.beliefs.item = Some(member.item);
                let OwnMember { ability, .. } = member;
                known.beliefs.shown_ability = Some(ability);
                // Not yet seen on the field (a lead at the start too), the ability it has is its
                // own: the one it comes in with.
                if off_field {
                    known.beliefs.own_ability = Some(ability);
                }
                known.slots = Some(member.moves.into_iter().flatten().collect());
                known.stages = member.stages;
                known.volatiles = member
                    .volatiles
                    .iter()
                    .map(|kind| (kind, Lasts::UntilEnded))
                    .collect();
            }
            BattleEvent::TurnStarted { turn } => self.turn = turn,
            BattleEvent::SwitchedIn {
                pokemon,
                side,
                ref details,
                ..
            } => {
                self.leave(pokemon.at, |_| {});
                // Seen again, standing: not fainted — one seen fainting was an Illusion's holder in
                // its guise, and an unmasking later leaves the one it showed so (`Knowledge`,
                // R-M10-47, R-M11-322). The faint stays counted: the side's left are those not seen
                // to fall.
                let seen = self.bench.remove(&pokemon.pokemon).map(|mut seen| {
                    seen.fainted = false;
                    seen
                });
                // Off the field as last seen; or, while a disguise stands as it, as it was seen
                // before the disguise came in (its record stashed then); else its sheet.
                let beliefs = match (&seen, self.shadowed.get(&pokemon.pokemon)) {
                    (Some(seen), _) | (None, Some(seen)) => seen.beliefs,
                    (None, None) => self.sheet_beliefs(side, details.species),
                };
                let slots = seen.as_ref().and_then(|seen| seen.slots.clone());
                if let Some(seen) = seen {
                    self.shadowed.insert(pokemon.pokemon, seen);
                }
                if let Some(position) = pokemon.at {
                    let mut member = Member::new(pokemon.pokemon, side, details, beliefs);
                    member.slots = slots;
                    self.arrive(position, member);
                }
                let shown = self
                    .active
                    .values()
                    .filter(|member| member.id == pokemon.pokemon)
                    .count();
                if shown > 1 {
                    self.twins.insert(pokemon.pokemon);
                }
            }
            BattleEvent::Left { pokemon } => {
                self.shadowed.remove(&pokemon.pokemon);
                self.leave(pokemon.at, |_| {});
            }
            // As it fell, its Tera too (the faint ends it with no line): the observer cannot
            // tell one that fell in another's guise.
            BattleEvent::Fainted { pokemon } => {
                if let Some(side) = self.get(pokemon).map(|member| member.side) {
                    self.fainted[side.index()] += 1;
                }
                self.shadowed.remove(&pokemon.pokemon);
                let own = self.own;
                self.leave(pokemon.at, |member| {
                    member.fainted = true;
                    member.hp = fainted_hp(member.hp);
                    member.status = None;
                    // Its side sees the faint end it (`delete pokemon.terastallized`).
                    if own == Some(member.side) {
                        member.terastallized = None;
                    }
                });
            }
            BattleEvent::Revived { pokemon, side, hp } => {
                self.fainted[side.index()] = self.fainted[side.index()].saturating_sub(1);
                if let Some(member) = self.member(pokemon) {
                    member.fainted = false;
                    member.hp = hp;
                    member.status = None;
                }
            }
            // The one standing there was the holder. The disguise is as it was seen as itself, or
            // as it showed itself, but for the Tera, which was the holder's.
            BattleEvent::IllusionEnded {
                disguise,
                pokemon,
                ref details,
            } => {
                let Some(position) = pokemon.at else {
                    return;
                };
                let Some(shown) = self.active.get(&position).cloned() else {
                    return;
                };
                // Its own side saw it as itself all along: only the ability shows.
                if shown.id == pokemon.pokemon {
                    if let Some(member) = self.member(pokemon) {
                        member.beliefs.ability_shown(AbilityId::ILLUSION);
                    }
                    return;
                }
                // What it showed in the disguise is its own (`Knowledge::unmask`); `-end|…|
                // Illusion` names its ability.
                let own = match self.bench.remove(&pokemon.pokemon) {
                    Some(member) => member.beliefs,
                    None => self.sheet_beliefs(shown.side, details.species),
                };
                let mut holder = Member::new(pokemon.pokemon, shown.side, details, own);
                holder.stages = shown.stages;
                holder.volatiles = shown.volatiles.clone();
                let worn = shown.beliefs;
                if worn.ability_set {
                    holder.beliefs.shown_ability = worn.shown_ability;
                    holder.beliefs.ability_changed = worn.ability_changed;
                    if !worn.ability_changed {
                        holder.beliefs.own_ability = worn.shown_ability;
                    }
                }
                if worn.item_set {
                    holder.beliefs.item = worn.item;
                    holder.beliefs.lost = worn.lost;
                }
                holder.beliefs.ability_shown(AbilityId::ILLUSION);
                // What a holder showed beside its twin is as ambiguous as the twin's.
                if self.twins.contains(&disguise.pokemon) {
                    self.twins.insert(pokemon.pokemon);
                }
                holder.transformed = shown.transformed.clone();
                holder.took = shown.took.clone();
                holder.mimicked = shown.mimicked;
                // What it showed in the disguise is its own.
                for record in &mut self.moves {
                    if record.stay == Some(shown.stay) {
                        record.shown = pokemon.pokemon;
                        record.stay = None;
                    }
                }
                self.arrive(position, holder);
                // The disguise is as it was seen as itself — off the field while the holder stood
                // as it (beside it, as two of one), or before the holder came in — or else as it
                // showed itself; what it is believed of its sheet, if anything.
                let sheet = self.sheet_beliefs(shown.side, shown.own_species);
                let shadowed = self.shadowed.remove(&disguise.pokemon);
                let mut seen = match self.bench.remove(&disguise.pokemon).or(shadowed) {
                    Some(seen) => seen,
                    None => {
                        let mut seen = shown;
                        seen.leave();
                        seen.beliefs = sheet;
                        seen
                    }
                };
                seen.terastallized = None;
                self.bench.insert(disguise.pokemon, seen);
            }
            BattleEvent::PositionsSwapped {
                pokemon: [first, second],
                ..
            } => {
                if let (Some(a), Some(b)) = (first.at, second.at)
                    && let (Some(one), Some(other)) =
                        (self.active.remove(&a), self.active.remove(&b))
                {
                    self.active.insert(a, other);
                    self.active.insert(b, one);
                }
            }
            BattleEvent::Damaged { pokemon, hp, .. }
            | BattleEvent::Healed { pokemon, hp, .. }
            | BattleEvent::HpSet { pokemon, hp, .. } => {
                if let Some(member) = self.member(pokemon) {
                    member.hp = hp;
                }
            }
            BattleEvent::StatusApplied {
                pokemon, status, ..
            } => {
                if let Some(member) = self.member(pokemon) {
                    member.status = Some(status);
                }
            }
            BattleEvent::StatusCured { pokemon, .. } => {
                if let Some(member) = self.member(pokemon) {
                    member.status = None;
                }
            }
            BattleEvent::StatStageChanged {
                pokemon,
                stat,
                stage,
                ..
            } => {
                let index = STATS.iter().position(|s| *s == stat).expect("a stat");
                if let Some(member) = self.member(pokemon) {
                    member.stages[index] = stage;
                }
            }
            // It takes its target's species and stages (Showdown `transformInto`).
            BattleEvent::Transformed { pokemon, into, .. } => {
                if let Some(target) = self.get(into).cloned()
                    && let Some(member) = self.member(pokemon)
                {
                    member.species = target.species;
                    member.stages = target.stages;
                }
            }
            BattleEvent::FormeChanged {
                pokemon,
                species,
                permanent,
                ..
            } => {
                if let Some(member) = self.member(pokemon) {
                    member.species = Some(species);
                    if permanent {
                        member.own_species = Some(species);
                    }
                }
            }
            BattleEvent::MegaEvolved {
                pokemon, species, ..
            } => {
                if let Some(member) = self.member(pokemon) {
                    member.species = Some(species);
                    member.own_species = Some(species);
                }
            }
            BattleEvent::Terastallized {
                pokemon, tera_type, ..
            } => {
                if let Some(member) = self.member(pokemon) {
                    member.terastallized = Some(tera_type);
                }
            }
            BattleEvent::VolatilesPassed {
                from,
                to,
                stages,
                kinds,
            } => {
                let Some(left) = self.get(from).cloned() else {
                    return;
                };
                if let Some(member) = self.member(to) {
                    if stages {
                        member.stages = left.stages;
                    }
                    for (kind, lasts) in left.left_with {
                        if kinds.contains(kind)
                            && !member.volatiles.iter().any(|(on, _)| *on == kind)
                        {
                            member.volatiles.push((kind, lasts));
                        }
                    }
                }
            }
            BattleEvent::VolatileStarted {
                pokemon,
                kind,
                lasts,
            } => {
                if let Some(member) = self.member(pokemon)
                    && !member.volatiles.iter().any(|(on, _)| *on == kind)
                {
                    member.volatiles.push((kind, lasts));
                }
            }
            BattleEvent::VolatileEnded { pokemon, kind } => {
                if let Some(member) = self.member(pokemon) {
                    member.volatiles.retain(|(on, _)| *on != kind);
                }
            }
            // An action: a move of its own (not Magic Coat's or Magic Bounce's reflection, which
            // runs no BeforeMove), or a `cant`. Focus Punch's focus is seen gone as it is used.
            BattleEvent::MoveUsed {
                user,
                move_id,
                called_by,
                ..
            } => {
                let reflected = matches!(
                    called_by,
                    Some(Cause::Move {
                        move_id: MoveId::MAGIC_COAT,
                        ..
                    }) | Some(Cause::Ability {
                        ability: AbilityId::MAGIC_BOUNCE,
                        ..
                    })
                );
                if let Some(member) = self.member(user)
                    && !reflected
                {
                    member.act();
                    if move_id == MoveId::FOCUS_PUNCH && called_by.is_none() {
                        member
                            .volatiles
                            .retain(|(on, _)| *on != VolatileConditionKind::FocusPunch);
                    }
                }
            }
            BattleEvent::CantMove {
                pokemon, reason, ..
            } => {
                if let Some(member) = self.member(pokemon) {
                    member.act();
                    if reason == CantReason::LostFocus {
                        member
                            .volatiles
                            .retain(|(on, _)| *on != VolatileConditionKind::FocusPunch);
                    }
                }
            }
            BattleEvent::MoveFailed {
                user,
                move_id: MoveId::SHELL_TRAP,
                ..
            } => {
                if let Some(member) = self.member(user) {
                    member
                        .volatiles
                        .retain(|(on, _)| *on != VolatileConditionKind::ShellTrap);
                }
            }
            BattleEvent::TurnEnded => {
                for member in self.active.values_mut() {
                    member
                        .volatiles
                        .retain(|(_, lasts)| *lasts != Lasts::ForTheTurn);
                }
            }
            BattleEvent::WeatherChanged { weather } => self.weather = weather,
            BattleEvent::TerrainChanged { terrain } => self.terrain = terrain,
            BattleEvent::FieldConditionStarted { kind } => {
                self.field.insert(key(kind));
            }
            BattleEvent::FieldConditionEnded { kind } => {
                self.field.remove(&key(kind));
            }
            BattleEvent::SideConditionStarted { side, kind }
            | BattleEvent::SideConditionLayered { side, kind, .. } => {
                self.side_conditions[side.index()].insert(key(kind));
            }
            BattleEvent::SideConditionEnded { side, kind } => {
                self.side_conditions[side.index()].remove(&key(kind));
            }
            BattleEvent::SideConditionsSwapped => self.side_conditions.swap(0, 1),
            _ => {}
        }
        self.learn(event);
    }

    /// The beliefs of the Pokémon an event names.
    fn beliefs(&mut self, named: PokemonAt) -> Option<&mut Beliefs> {
        self.member(named).map(|member| &mut member.beliefs)
    }

    /// What `event` shows of abilities and items (the disclosures' table, §47.0 item 12): its
    /// sources (`Cause`, which an event names where it shows them or they were shown), and its
    /// own.
    fn learn(&mut self, event: &BattleEvent) {
        for cause in causes(event) {
            match cause {
                Cause::Ability { pokemon, ability } => {
                    if let Some(beliefs) = self.beliefs(pokemon) {
                        beliefs.ability_shown(ability);
                    }
                }
                Cause::Item { pokemon, item } => {
                    // Sticky Barb's damage to its own holder names it, whatever it lost before.
                    let own_barb = item == ItemId::STICKY_BARB
                        && matches!(event, BattleEvent::Damaged { pokemon: hurt, .. } if *hurt == pokemon);
                    if let Some(beliefs) = self.beliefs(pokemon) {
                        if own_barb {
                            beliefs.item_shown(item);
                        } else {
                            beliefs.item_acted(item);
                        }
                    }
                }
                _ => {}
            }
        }
        let shown = |fold: &mut Self, named: PokemonAt, learn: &dyn Fn(&mut Beliefs)| {
            if let Some(beliefs) = fold.beliefs(named) {
                learn(beliefs);
            }
        };
        match *event {
            BattleEvent::AbilityShown { pokemon, ability } => {
                shown(self, pokemon, &|b| b.ability_shown(ability));
            }
            BattleEvent::AbilityChanged {
                pokemon,
                ability,
                previous,
                ..
            } => match previous {
                None => shown(self, pokemon, &|b| b.own_ability_shown(ability)),
                Some(old) => shown(self, pokemon, &|b| {
                    b.ability_replaced(Some(old), Some(ability))
                }),
            },
            BattleEvent::AbilitiesSwapped {
                source,
                target,
                abilities,
            } => match abilities {
                Some((mine, theirs)) => {
                    shown(self, source, &|b| {
                        b.ability_replaced(Some(mine), Some(theirs))
                    });
                    shown(self, target, &|b| {
                        b.ability_replaced(Some(theirs), Some(mine))
                    });
                }
                None => {
                    shown(self, source, &|b| b.ability_replaced(None, None));
                    shown(self, target, &|b| b.ability_replaced(None, None));
                }
            },
            BattleEvent::CantMove {
                pokemon,
                reason: CantReason::Truant,
                ..
            } => shown(self, pokemon, &|b| b.ability_shown(AbilityId::TRUANT)),
            BattleEvent::MoveFailed {
                reason: FailReason::Ability { holder, ability },
                ..
            } => shown(self, holder, &|b| b.ability_shown(ability)),
            BattleEvent::MoveBlocked {
                target,
                reason: BlockReason::Ability(ability),
                ..
            } => shown(self, target, &|b| b.ability_shown(ability)),
            BattleEvent::MoveBlocked {
                target,
                reason: BlockReason::Item(item),
                ..
            } => shown(self, target, &|b| b.item_shown(item)),
            BattleEvent::ItemShown { pokemon, item, .. }
            | BattleEvent::ItemGained { pokemon, item, .. }
            | BattleEvent::MegaEvolved {
                pokemon,
                stone: Some(item),
                ..
            }
            | BattleEvent::ZPowered {
                pokemon,
                crystal: Some(item),
                ..
            } => shown(self, pokemon, &|b| b.item_shown(item)),
            BattleEvent::ItemActivated { pokemon, item } => {
                shown(self, pokemon, &|b| b.item_acted(item));
            }
            BattleEvent::ItemRemoved { pokemon, item, .. } => {
                shown(self, pokemon, &|b| b.item_lost(item));
            }
            // Its ability is `into`'s, as known of it (no line); its moves are the ones known of
            // `into` (Gen 1: of the one `into` itself took them from).
            BattleEvent::Transformed {
                pokemon,
                into,
                moves,
                ..
            } => {
                // Its side sees the ability it took (in its next state); it knows every move it
                // took, as the moves of their owner — `into`, or the one `into` took them from.
                let owner = self
                    .get(into)
                    .and_then(|member| member.transformed.as_ref().map(|(owner, _)| *owner))
                    .unwrap_or(into.pokemon);
                let own_side = self
                    .get(pokemon)
                    .is_some_and(|member| self.own == Some(member.side));
                if own_side {
                    for move_id in moves.into_iter().flatten() {
                        if !self.copied.contains(&(owner, move_id)) {
                            self.copied.push((owner, move_id));
                        }
                    }
                } else {
                    let theirs = self
                        .get(into)
                        .and_then(|member| member.beliefs.shown_ability);
                    shown(self, pokemon, &|b| {
                        b.shown_ability = theirs;
                        b.ability_changed = true;
                        b.ability_set = true;
                    });
                }
                // Into one of the observer's own (the moves' owner): the moves it took are the
                // ones named.
                let owners_own = self
                    .active
                    .values()
                    .chain(self.bench.values())
                    .find(|member| member.id == owner)
                    .is_some_and(|member| self.own == Some(member.side));
                let took = (!own_side && owners_own && moves.iter().any(Option::is_some))
                    .then(|| moves.into_iter().flatten().collect());
                // The moves it took replace its own, a copy Mimic made among them.
                if let Some(member) = self.member(pokemon) {
                    member.transformed = Some((owner, Vec::new()));
                    member.took = took;
                    member.mimicked = None;
                }
            }
            // The moves an event shows (the disclosures' `MoveUsed`, `MoveShown`, `MoveCopied`).
            BattleEvent::MoveUsed {
                user,
                own_move: Some(own),
                ..
            } => self.note(user, own, 1),
            BattleEvent::MoveUsed {
                user,
                move_id,
                called_by:
                    Some(Cause::Move {
                        move_id: MoveId::SLEEP_TALK,
                        ..
                    }),
                ..
            } => self.note(user, move_id, 0),
            BattleEvent::CantMove {
                pokemon,
                reason,
                move_id: Some(move_id),
            } if reason != CantReason::LostFocus => self.note(pokemon, move_id, 0),
            // A PP change with a cause names the move to everyone (Spite, a Leppa Berry, Grudge);
            // one without is the PP its own side saw it spend (`PpSpent`, rendered to that side
            // alone), which shows no one else anything — a transformed one's Max Move spends its
            // target's move unseen (`Knowledge::note_move` takes the moves shown to all).
            BattleEvent::MoveRevealed {
                pokemon, move_id, ..
            }
            | BattleEvent::PpChanged {
                pokemon,
                move_id,
                cause: Some(_),
                ..
            } => self.note(pokemon, move_id, 0),
            // A turn-start charge names its move (`-singleturn|p|move: Focus Punch`).
            BattleEvent::VolatileStarted { pokemon, kind, .. } => {
                let charged = match kind {
                    VolatileConditionKind::FocusPunch => Some(MoveId::FOCUS_PUNCH),
                    VolatileConditionKind::ShellTrap => Some(MoveId::SHELL_TRAP),
                    VolatileConditionKind::BeakBlast => Some(MoveId::BEAK_BLAST),
                    _ => None,
                };
                if let Some(move_id) = charged {
                    self.note(pokemon, move_id, 0);
                }
            }
            // Sketch becomes the move for good; Mimic's stands in its place for the stay.
            BattleEvent::MoveCopied {
                pokemon,
                move_id,
                by: MoveId::SKETCH,
                ..
            } => {
                let Some(member) = self.member(pokemon) else {
                    return;
                };
                // Every record of its Sketch (one per stay, the sheet's among them): the move, its
                // uses gone (`Knowledge` keeps one record a move).
                let shown = member.id;
                let mut sketched = false;
                for record in &mut self.moves {
                    if record.shown == shown && record.move_id == MoveId::SKETCH {
                        record.move_id = move_id;
                        record.uses = 0;
                        sketched = true;
                    }
                }
                if !sketched {
                    self.note(pokemon, move_id, 0);
                }
            }
            BattleEvent::MoveCopied {
                pokemon,
                move_id,
                drawn_from,
                ..
            } => {
                if let Some(member) = self.member(pokemon) {
                    member.mimicked = Some((move_id, 0));
                }
                if let Some(from) = drawn_from {
                    self.note(from, move_id, 0);
                }
            }
            // A forme for good brings its own ability, unnamed (but Disguise's, Ice Face's).
            BattleEvent::FormeChanged {
                pokemon,
                permanent: true,
                keeps_ability: false,
                ..
            } => shown(self, pokemon, &|b| {
                b.own_ability = None;
                b.ability_set = true;
            }),
            _ => {}
        }
    }
}
