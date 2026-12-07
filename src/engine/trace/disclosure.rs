//! What an event shows everyone (`disclosures`): the state's knowledge takes it in as
//! control goes back (DESIGN.md §47.0 item 12).

use crate::engine::before_move::{BeforeMoveBlockReason, CanMoveResult};
use crate::engine::context::EffectSource;
use crate::engine::damage::HitBlockReason;
use crate::ids::MoveId;
use crate::state::VolatileConditionKind;

use super::event::TraceEvent;
use super::reasons::{AbilityChangeLine, CureReason, MoveFailReason};

impl TraceEvent {
    /// Whether the event is one of the kinds `disclosures` may disclose something for: one test
    /// of the kind, which `push` asks every event before the table.
    #[inline]
    pub fn may_disclose(&self) -> bool {
        matches!(
            self,
            Self::Switched { .. }
                | Self::LeadSentOut { .. }
                | Self::IllusionEnded { .. }
                | Self::LeftTheField { .. }
                | Self::Fainted { .. }
                | Self::Revived { .. }
                | Self::StatusCured { .. }
                | Self::FormeChanged { .. }
                | Self::AbilityActivated { .. }
                | Self::AbilityChanged { .. }
                | Self::AbilitiesSwapped { .. }
                | Self::ItemActivated { .. }
                | Self::ItemRevealed { .. }
                | Self::ItemAnnounced { .. }
                | Self::ItemSwappedAway { .. }
                | Self::ItemReceived { .. }
                | Self::ItemRestored { .. }
                | Self::ItemConsumed { .. }
                | Self::ItemEaten { .. }
                | Self::ItemTaken { .. }
                | Self::DamageApplied { .. }
                | Self::HealApplied { .. }
                | Self::HpSet { .. }
                | Self::StatChanged { .. }
                | Self::StatChangeBlocked {
                    shown_by: Some(_),
                    ..
                }
                | Self::StatusBlocked {
                    shown_by: Some(_),
                    ..
                }
                | Self::VolatileBlocked { .. }
                | Self::DancerActivated { .. }
                | Self::MegaEvolved { item: Some(_), .. }
                | Self::ZPower {
                    crystal: Some(_),
                    ..
                }
                | Self::StatusApplied { .. }
                | Self::TypesChanged { .. }
                | Self::PpRestored { .. }
                | Self::MoveReflected { .. }
                | Self::TargetRedirected { .. }
                | Self::DragOutBlocked { .. }
                | Self::DamageReduced { .. }
                | Self::MoveUsed { .. }
                | Self::BeforeMoveResolved {
                    result: CanMoveResult::Blocked(_),
                    ..
                }
                | Self::MoveFailed {
                    reason: MoveFailReason::NoPp
                        | MoveFailReason::Ability { .. }
                        | MoveFailReason::BeforeMove(_),
                    ..
                }
                | Self::MoveFailed {
                    move_id: MoveId::SHELL_TRAP,
                    reason: MoveFailReason::NoEffect,
                    ..
                }
                | Self::HitBlocked {
                    reason: HitBlockReason::Ability(_) | HitBlockReason::Item(_),
                    ..
                }
                | Self::MovedWithoutPp { .. }
                | Self::MoveForewarned { .. }
                | Self::PpReduced { .. }
                | Self::Transformed { .. }
                | Self::MoveSlotsRewritten { .. }
                | Self::VolatileStarted { .. }
                | Self::VolatileEnded { .. }
                | Self::PassedOn { .. }
                | Self::DynamaxStarted { .. }
                | Self::DynamaxEnded { .. }
                | Self::Upkeep
        )
    }

    /// What the event shows everyone (DESIGN.md §47.0 item 12): the one table of the views'
    /// disclosures, at most two an event. An event `push_with` may leave unbuilt shows nothing
    /// (`tests/battle_view.rs`).
    pub fn disclosures(&self) -> [Option<crate::state::Disclosure>; 2] {
        use crate::state::Disclosure;
        let one = |disclosure| [disclosure, None];
        match self {
            Self::Switched {
                incoming: pokemon,
                seen_as,
                ..
            }
            | Self::LeadSentOut {
                pokemon, seen_as, ..
            } => one(Some(Disclosure::Appeared {
                pokemon: *pokemon,
                seen_as: *seen_as,
            })),
            // The holder is seen as itself.
            // `-end|holder|Illusion` names the ability.
            Self::IllusionEnded {
                holder,
                disguise,
                shown,
                ..
            } => [
                Some(Disclosure::Unmasked {
                    holder: *holder,
                    disguise: *disguise,
                    shown: *shown,
                }),
                Some(Disclosure::AbilityShown(
                    *holder,
                    crate::ids::AbilityId::ILLUSION,
                )),
            ],
            Self::LeftTheField {
                pokemon,
                seen_as,
                sighting,
            } => one(Some(Disclosure::Left {
                pokemon: *pokemon,
                seen_as: *seen_as,
                sighting: *sighting,
            })),
            Self::Fainted {
                pokemon, sighting, ..
            } => one(Some(Disclosure::Fainted(*pokemon, *sighting))),
            Self::Revived { pokemon, sighting } => {
                one(Some(Disclosure::Revived(*pokemon, *sighting)))
            }
            // A curing ability shows itself in its own event (Shed Skin, Hydration, Healer — the
            // last cures another); Natural Cure's line is `[silent]`.
            // A faint takes the status with no line of its own: an Illusion's holder fainting in
            // its guise is not seen cured (R-M10-44).
            Self::StatusCured {
                reason: CureReason::Fainted,
                ..
            } => [None, None],
            Self::StatusCured {
                target, seen_as, ..
            } => one(Some(Disclosure::Cured {
                pokemon: *target,
                seen_as: *seen_as,
            })),
            // A change for good names no ability (`detailschange`); one for the battle names
            // its ability (`-formechange … [from] ability: …`) but Zen Mode's, which goes through
            // its `zenmode` volatile, unnamed, and back `[silent]`, and Gulp Missile's, which the
            // move makes (`formeChange(forme, move)`: Surf, Dive).
            Self::FormeChanged {
                pokemon,
                species,
                permanent: true,
                keeps_ability,
                ..
            } => one(Some(Disclosure::FormeShown {
                pokemon: *pokemon,
                species: *species,
                keeps_ability: *keeps_ability,
            })),
            Self::FormeChanged {
                source:
                    EffectSource::Ability {
                        ability:
                            crate::ids::AbilityId::ZEN_MODE | crate::ids::AbilityId::GULP_MISSILE,
                        ..
                    },
                ..
            } => [None, None],
            Self::FormeChanged { source, .. } => one(shown_by(*source, false)),
            Self::AbilityActivated { source, ability } => {
                one(Some(Disclosure::AbilityShown(*source, *ability)))
            }
            // A change the event does not name (the move or ability that names it shows it
            // after, where it does).
            Self::AbilityChanged {
                pokemon,
                to,
                line: AbilityChangeLine::Forme,
                ..
            } => one(Some(Disclosure::OwnAbilityShown(*pokemon, *to))),
            Self::AbilityChanged {
                line: AbilityChangeLine::Copied,
                ..
            } => one(None),
            Self::AbilityChanged {
                pokemon,
                from,
                to,
                line: AbilityChangeLine::Named { source },
            } => [
                Some(Disclosure::AbilityReplaced {
                    pokemon: *pokemon,
                    old: *from,
                    new: *to,
                }),
                source.map(|source| Disclosure::AbilityShown(source, *to)),
            ],
            Self::AbilitiesSwapped {
                source,
                target,
                named: Some((mine, theirs)),
            } => [
                Some(Disclosure::AbilityReplaced {
                    pokemon: *source,
                    old: *mine,
                    new: *theirs,
                }),
                Some(Disclosure::AbilityReplaced {
                    pokemon: *target,
                    old: *theirs,
                    new: *mine,
                }),
            ],
            Self::AbilitiesSwapped {
                source,
                target,
                named: None,
            } => [
                Some(Disclosure::AbilityChanged(*source)),
                Some(Disclosure::AbilityChanged(*target)),
            ],
            // Eject Button, Red Card, a Custap Berry go off as they are used up.
            Self::ItemActivated { holder, item } => {
                one(Some(Disclosure::ItemActed(*holder, *item)))
            }
            // Frisk's line names the frisker's ability too (`[from] ability: Frisk|[of] by`), and
            // the holder where it can be told (Gen 4-5 leave it out among two foes).
            Self::ItemRevealed {
                holder,
                item,
                by,
                identified,
            } => [
                identified.then_some(Disclosure::ItemShown(*holder, *item)),
                Some(Disclosure::AbilityShown(*by, crate::ids::AbilityId::FRISK)),
            ],
            Self::ItemAnnounced { holder, item, .. } => {
                one(Some(Disclosure::ItemShown(*holder, *item)))
            }
            // Harvest's `-item|holder|berry|[from] ability: Harvest` names it (R-M10-40).
            Self::ItemRestored {
                holder,
                item,
                source,
            } => [
                Some(Disclosure::ItemShown(*holder, *item)),
                shown_by(*source, false),
            ],
            Self::ItemReceived {
                receiver,
                item,
                seen: true,
                ..
            } => one(Some(Disclosure::ItemShown(*receiver, *item))),
            Self::ItemConsumed {
                holder,
                item,
                seen: true,
            }
            | Self::ItemSwappedAway { holder, item }
            | Self::ItemEaten { holder, item }
            | Self::ItemTaken {
                holder,
                item,
                seen: true,
                ..
            } => one(Some(Disclosure::ItemLost(*holder, *item))),
            // An item changing hands or used up unannounced (Sticky Barb passing on, Natural
            // Gift's berry, a swap's takes) shows nothing: what was seen stands (R-M10-40).
            // Regenerator heals in silence as its holder leaves.
            Self::HealApplied {
                source:
                    EffectSource::Ability {
                        ability: crate::ids::AbilityId::REGENERATOR,
                        ..
                    },
                ..
            } => [None, None],
            // An item at work the holder keeps (`[from] item: …`): Life Orb's, Rocky Helmet's,
            // Sticky Barb's damage, a Toxic Orb's status, Leftovers', Black Sludge's, Shell
            // Bell's heal. A berry's effect names it too, but the berry is gone by then — or
            // never was the eater's (Bug Bite, Pluck, Fling) — and its loss shows what there is.
            // Sticky Barb's residual names the holder's own, whatever it lost before (it came
            // back unannounced through a contact move, R-M10-40).
            Self::DamageApplied {
                target,
                hp_after,
                source:
                    EffectSource::Item {
                        pokemon,
                        item: item @ crate::ids::ItemId::STICKY_BARB,
                    },
                ..
            } if pokemon == target => [
                Some(Disclosure::ItemShown(*target, *item)),
                Some(Disclosure::HpShown(*target, *hp_after)),
            ],
            Self::DamageApplied {
                target,
                hp_after,
                source,
                ..
            } => [
                shown_by(*source, true),
                Some(Disclosure::HpShown(*target, *hp_after)),
            ],
            // A status an ability inflicts names it in its own event, where the line does
            // (`BattleContext::inflict_status_by_ability`); an item's (Toxic Orb) is at work.
            Self::StatusApplied {
                source: source @ EffectSource::Item { .. },
                ..
            } => one(shown_by(*source, true)),
            Self::HealApplied {
                target,
                hp_after,
                source,
                ..
            } => [
                shown_by(
                    *source,
                    matches!(
                        source,
                        EffectSource::Item {
                            item: crate::ids::ItemId::LEFTOVERS
                                | crate::ids::ItemId::BLACK_SLUDGE
                                | crate::ids::ItemId::SHELL_BELL,
                            ..
                        }
                    ),
                ),
                Some(Disclosure::HpShown(*target, *hp_after)),
            ],
            Self::HpSet {
                target, hp_after, ..
            } => one(Some(Disclosure::HpShown(*target, *hp_after))),
            Self::StatChanged { source, .. } | Self::TypesChanged { source, .. } => {
                one(shown_by(*source, false))
            }
            Self::ZPower {
                actor,
                crystal: Some(crystal),
                ..
            }
            | Self::MegaEvolved {
                pokemon: actor,
                item: Some(crystal),
                ..
            } => one(Some(Disclosure::ItemShown(*actor, *crystal))),
            Self::DancerActivated { dancer, .. } => one(Some(Disclosure::AbilityShown(
                *dancer,
                crate::ids::AbilityId::DANCER,
            ))),
            // The refusal's line names the ability, or the item the holder keeps (Clear Amulet).
            Self::StatChangeBlocked {
                shown_by: Some(by), ..
            }
            | Self::StatusBlocked {
                shown_by: Some(by), ..
            }
            | Self::VolatileBlocked { by, .. } => one(shown_by(*by, true)),
            // A Leppa Berry names the move it restores.
            Self::PpRestored {
                pokemon,
                move_id,
                source,
                ..
            } => [
                shown_by(*source, false),
                Some(Disclosure::MoveShown(*pokemon, *move_id)),
            ],
            // Its own action's move (DESIGN.md §47.0 item 13); a move Sleep Talk calls is one of
            // the user's own. A `move` line is an action but a reflection's (Magic Coat, Magic
            // Bounce: no BeforeMove).
            Self::MoveUsed {
                actor,
                own_move: Some(own),
                ..
            } => [
                Some(Disclosure::MoveUsed(*actor, *own)),
                Some(Disclosure::Acted(*actor)),
            ],
            Self::MoveUsed {
                actor,
                move_id,
                called_by: Some(crate::state::CallSource::Move(MoveId::SLEEP_TALK)),
                ..
            } => [
                Some(Disclosure::MoveShown(*actor, *move_id)),
                Some(Disclosure::Acted(*actor)),
            ],
            Self::MoveUsed {
                called_by:
                    Some(
                        crate::state::CallSource::Move(MoveId::MAGIC_COAT)
                        | crate::state::CallSource::Ability(crate::ids::AbilityId::MAGIC_BOUNCE),
                    ),
                ..
            } => [None, None],
            Self::MoveUsed { actor, .. } => one(Some(Disclosure::Acted(*actor))),
            // `cant|p|nopp|move`: the move named, and an action (the client's `cantUseMove`
            // clears the move-long volatiles: a recharge's, R-M11-207).
            Self::MovedWithoutPp { actor, move_id }
            | Self::MoveFailed {
                actor,
                move_id,
                reason: MoveFailReason::NoPp,
                ..
            } => [
                Some(Disclosure::MoveShown(*actor, *move_id)),
                Some(Disclosure::Acted(*actor)),
            ],
            // A `cant` naming the action's move; any `cant` is an action (Sky Drop's carried
            // Pokémon and Commander's Tatsugiri stay silent, and a confused Pokémon hitting
            // itself shows `-activate|p|confusion`, no `cant`).
            Self::BeforeMoveResolved {
                actor,
                own_move: Some(own),
                result:
                    CanMoveResult::Blocked(
                        BeforeMoveBlockReason::Disabled
                        | BeforeMoveBlockReason::Gravity
                        | BeforeMoveBlockReason::Taunt
                        | BeforeMoveBlockReason::Imprison
                        | BeforeMoveBlockReason::HealBlock,
                    ),
            } => [
                Some(Disclosure::MoveShown(*actor, *own)),
                Some(Disclosure::Acted(*actor)),
            ],
            // A Choice lock's refusal (Gen 7+ `choicelock.onBeforeMove`) is no `cant`: a `move`
            // line, `[still]`, then `-fail` — a use as anyone sees it, though no PP goes (that
            // it went nowhere would tell of the Choice item, R-M10-53).
            Self::BeforeMoveResolved {
                actor,
                own_move: Some(own),
                result: CanMoveResult::Blocked(BeforeMoveBlockReason::ChoiceLock),
            } => [
                Some(Disclosure::MoveUsed(*actor, *own)),
                Some(Disclosure::Acted(*actor)),
            ],
            // Focus Punch's lost focus, past BeforeMove (`beforeMoveCallback`: `cant|p|Focus
            // Punch|Focus Punch`, R-M10-41), an action; its charge named the move. The focus is
            // seen gone (the client's `cantUseMove`), though it lasts the turn (R-M10-43).
            Self::MoveFailed {
                actor,
                reason: MoveFailReason::BeforeMove(BeforeMoveBlockReason::LostFocus),
                ..
            } => [
                Some(Disclosure::Acted(*actor)),
                Some(Disclosure::VolatileEnded(
                    *actor,
                    VolatileConditionKind::FocusPunch,
                )),
            ],
            // A BeforeMove that stopped a dance (a full `runMove`, no `BeforeMoveResolved`:
            // `cant|dancer|recharge` …) is an action too, as the client's `cantUseMove` reads it:
            // the move-long volatiles go (a recharge's, R-M11-207). The same exceptions as an own
            // action's: no `cant` line.
            Self::MoveFailed {
                actor,
                reason: MoveFailReason::BeforeMove(reason),
                ..
            } if !matches!(
                reason,
                BeforeMoveBlockReason::SkyDropped
                    | BeforeMoveBlockReason::Commanding
                    | BeforeMoveBlockReason::Confusion
                    | BeforeMoveBlockReason::WakingTurn
            ) =>
            {
                one(Some(Disclosure::Acted(*actor)))
            }
            // Shell Trap not sprung (`onTryMove`: `cant|p|Shell Trap|Shell Trap`): the trap is
            // seen gone the same way, though it too lasts the turn.
            Self::MoveFailed {
                actor,
                move_id: MoveId::SHELL_TRAP,
                reason: MoveFailReason::NoEffect,
                ..
            } => one(Some(Disclosure::VolatileEnded(
                *actor,
                VolatileConditionKind::ShellTrap,
            ))),
            // Truant names itself (`cant|p|ability: Truant`).
            Self::BeforeMoveResolved {
                actor,
                result: CanMoveResult::Blocked(BeforeMoveBlockReason::Truant),
                ..
            } => [
                Some(Disclosure::AbilityShown(
                    *actor,
                    crate::ids::AbilityId::TRUANT,
                )),
                Some(Disclosure::Acted(*actor)),
            ],
            // An ability that refuses a move as it starts names itself and its holder (Damp:
            // `cant|user|ability: Damp|move|[of] holder`), or as it would hit (`-immune|target|[from]
            // ability: Levitate`, Volt Absorb's heal, Flash Fire's `-start`, Telepathy's
            // `-activate` …).
            Self::MoveFailed {
                reason: MoveFailReason::Ability { holder, ability },
                ..
            } => one(Some(Disclosure::AbilityShown(*holder, *ability))),
            Self::HitBlocked {
                target,
                reason: HitBlockReason::Ability(ability),
                shown: true,
                ..
            } => one(Some(Disclosure::AbilityShown(*target, *ability))),
            // Safety Goggles' (`-activate|p|item: Safety Goggles|move`) and Ability Shield's
            // (`-block|p|item: Ability Shield`) refusals name the item (R-M10-46).
            Self::HitBlocked {
                target,
                reason: HitBlockReason::Item(item),
                ..
            } => one(Some(Disclosure::ItemShown(*target, *item))),
            Self::BeforeMoveResolved {
                result:
                    CanMoveResult::Blocked(
                        BeforeMoveBlockReason::SkyDropped
                        | BeforeMoveBlockReason::Commanding
                        | BeforeMoveBlockReason::Confusion
                        | BeforeMoveBlockReason::WakingTurn,
                    ),
                ..
            } => [None, None],
            Self::BeforeMoveResolved {
                actor,
                result: CanMoveResult::Blocked(_),
                ..
            } => one(Some(Disclosure::Acted(*actor))),
            // A volatile that shows itself as it starts (`-start`, `-singleturn`, `-singlemove`
            // …, DESIGN.md §47.0 item 13), and goes; a turn-start charge names the move too
            // (`-singleturn|p|move: Focus Punch`).
            Self::VolatileStarted { target, kind } => [
                Some(Disclosure::VolatileStarted(*target, *kind)),
                match kind {
                    VolatileConditionKind::FocusPunch => Some(MoveId::FOCUS_PUNCH),
                    VolatileConditionKind::ShellTrap => Some(MoveId::SHELL_TRAP),
                    VolatileConditionKind::BeakBlast => Some(MoveId::BEAK_BLAST),
                    _ => None,
                }
                .map(|move_id| Disclosure::MoveShown(*target, move_id)),
            ],
            Self::VolatileEnded {
                target,
                kind,
                seen: true,
            } => one(Some(Disclosure::VolatileEnded(*target, *kind))),
            // The turn's end is over (Showdown's `upkeep`).
            Self::Upkeep => one(Some(Disclosure::TurnEnded)),
            // Dynamax has events of its own (`-start|p|Dynamax`, `-end|p|Dynamax`).
            Self::DynamaxStarted { pokemon } => one(Some(Disclosure::VolatileStarted(
                *pokemon,
                VolatileConditionKind::Dynamax,
            ))),
            Self::DynamaxEnded { pokemon } => one(Some(Disclosure::VolatileEnded(
                *pokemon,
                VolatileConditionKind::Dynamax,
            ))),
            Self::PassedOn {
                from,
                to,
                lets_through,
                ..
            } => one(Some(Disclosure::VolatilesPassed {
                from: *from,
                to: *to,
                kinds: *lets_through,
            })),
            Self::MoveForewarned {
                foe,
                move_id,
                identified: true,
                ..
            } => one(Some(Disclosure::MoveShown(*foe, *move_id))),
            // Pressure's PP goes unseen; Spite's, Eerie Spell's, Grudge's names the move.
            Self::PpReduced {
                source: EffectSource::Ability { .. },
                ..
            } => [None, None],
            Self::PpReduced {
                pokemon, move_id, ..
            } => one(Some(Disclosure::MoveShown(*pokemon, *move_id))),
            // Imposter names itself (`-transform … [from] ability: Imposter`).
            // Imposter's own name first: the ability is the target's after.
            Self::Transformed {
                user,
                into,
                by,
                copied,
            } => [
                by.map(|ability| Disclosure::AbilityShown(*user, ability)),
                Some(Disclosure::Transformed {
                    pokemon: *user,
                    into: *into,
                    copied: *copied,
                }),
            ],
            Self::MoveSlotsRewritten {
                pokemon,
                move_id,
                by,
                drawn_from,
                ..
            } => [
                Some(Disclosure::MoveCopied {
                    pokemon: *pokemon,
                    move_id: *move_id,
                    by: *by,
                }),
                drawn_from.map(|from| Disclosure::MoveShown(from, *move_id)),
            ],
            Self::MoveReflected { by, .. }
            | Self::TargetRedirected { by, .. }
            | Self::DragOutBlocked { by, .. }
            | Self::DamageReduced { by, .. } => one(shown_by(*by, true)),
            _ => [None, None],
        }
    }
}

/// What an effect at work shows of its source: an ability names itself (`[from] ability: …`);
/// an item, where `held` says the holder keeps it, is seen at work (`[from] item: …`).
fn shown_by(source: EffectSource, held: bool) -> Option<crate::state::Disclosure> {
    use crate::state::Disclosure;
    match source {
        EffectSource::Ability { pokemon, ability } => {
            Some(Disclosure::AbilityShown(pokemon, ability))
        }
        EffectSource::Item { pokemon, item } if held => Some(Disclosure::ItemActed(pokemon, item)),
        _ => None,
    }
}
