//! A trace event rendered for one observer (DESIGN.md §48.4.5): what the views show, by the same
//! rules — a Pokémon under the identity it shows the observer, an ability or item named where the
//! battle has shown it, a volatile where its generation shows it.

use std::cmp::Ordering;

use crate::dex::ResolvedDex;
use crate::engine::{
    self, AbilityChangeLine, BeforeMoveBlockReason, CanMoveResult, CureReason, EffectSource,
    HitBlockReason, MoveFailReason, TraceEvent,
};
use crate::ids::{AbilityId, ItemId, MoveId, PokemonId, PositionId, SideId, SpeciesId};
use crate::rules::{Fraction, ResolvedRules};
use crate::state::{
    BattleState, CallSource, Disclosure, FieldConditionKind, Gender, MemberSheet, PokemonState,
    QueueRequest, SideConditionKind, Sighting, Stat, VolatileConditionKind, VolatileSet,
};
use crate::view::{self, Eye, Hp, Seen};

use super::battle_event::{
    BattleEvent, BlockReason, CantReason, Cause, Details, Effectiveness, FailReason, ItemLoss,
    Lasts, OwnMember, PokemonAt, PreviewSheet, SwitchKind, TurnOrder, VolatileKinds,
};

/// Whether `event` may show an observer something: the log notes it as it is pushed, the
/// renderer says what (`Renderer::render`). Exhaustive with it: an event noted here and rendered
/// as nothing is the renderer's choice, one rendered and not noted here a bug (checked in debug
/// builds).
pub(crate) fn noted(event: &TraceEvent) -> bool {
    matches!(
        event,
        TraceEvent::Upkeep
            | TraceEvent::BattleFinished { .. }
            | TraceEvent::MoveUsed { .. }
            | TraceEvent::BeforeMoveResolved {
                result: CanMoveResult::Blocked(_),
                ..
            }
            | TraceEvent::MoveFailed { shown: true, .. }
            | TraceEvent::MovedWithoutPp { .. }
            | TraceEvent::ChargeStarted { .. }
            | TraceEvent::FutureAttackForeseen { .. }
            | TraceEvent::FutureAttackStruck { .. }
            | TraceEvent::HitBlocked { shown: true, .. }
            | TraceEvent::MoveForewarned {
                identified: true,
                ..
            }
            | TraceEvent::MoveSlotsRewritten { .. }
            | TraceEvent::MoveReflected { .. }
            | TraceEvent::TargetRedirected { .. }
            | TraceEvent::PpSpent { .. }
            | TraceEvent::PpRestored { .. }
            | TraceEvent::PpReduced { .. }
            | TraceEvent::LeadSentOut { .. }
            | TraceEvent::Switched { .. }
            | TraceEvent::DraggedOut { .. }
            | TraceEvent::LeftTheField { .. }
            | TraceEvent::Fainted { .. }
            | TraceEvent::Revived { .. }
            | TraceEvent::IllusionEnded { .. }
            | TraceEvent::PositionsSwapped { .. }
            | TraceEvent::DamageApplied { .. }
            | TraceEvent::HpCostPaid { .. }
            | TraceEvent::HealApplied { .. }
            | TraceEvent::HpSet { .. }
            | TraceEvent::DynamaxStarted { .. }
            | TraceEvent::DynamaxEnded { .. }
            | TraceEvent::StatusApplied { .. }
            | TraceEvent::StatusCured { .. }
            | TraceEvent::StatChanged { .. }
            | TraceEvent::StatChangeBlocked {
                shown_by: Some(_),
                ..
            }
            | TraceEvent::StatusBlocked {
                shown_by: Some(_),
                ..
            }
            | TraceEvent::VolatileBlocked { .. }
            | TraceEvent::TypesChanged { .. }
            | TraceEvent::TypeAdded { .. }
            | TraceEvent::VolatileStarted { .. }
            | TraceEvent::VolatileEnded { .. }
            | TraceEvent::PassedOn { .. }
            | TraceEvent::DamageReduced { .. }
            | TraceEvent::DragOutBlocked { .. }
            | TraceEvent::Transformed { .. }
            | TraceEvent::FormeChanged { .. }
            | TraceEvent::FormeRegressed { .. }
            | TraceEvent::MegaEvolved { .. }
            | TraceEvent::Terastallized { .. }
            | TraceEvent::ZPower { .. }
            | TraceEvent::AbilityActivated { .. }
            | TraceEvent::DancerActivated { .. }
            | TraceEvent::AbilityChanged { .. }
            | TraceEvent::AbilitiesSwapped { .. }
            | TraceEvent::ItemActivated { .. }
            | TraceEvent::ItemRevealed { .. }
            | TraceEvent::ItemAnnounced { .. }
            | TraceEvent::ItemRestored { .. }
            | TraceEvent::ItemReceived { .. }
            | TraceEvent::ItemConsumed { .. }
            | TraceEvent::ItemEaten { .. }
            | TraceEvent::ItemTaken { .. }
            | TraceEvent::ItemSwappedAway { .. }
            | TraceEvent::WeatherChanged { .. }
            | TraceEvent::WeatherUpkeep { .. }
            | TraceEvent::TerrainChanged { .. }
            | TraceEvent::FieldConditionStarted { .. }
            | TraceEvent::FieldConditionEnded { .. }
            | TraceEvent::SideConditionStarted { .. }
            | TraceEvent::SideConditionLayered { .. }
            | TraceEvent::SideConditionEnded { .. }
            | TraceEvent::SideConditionsSwapped
            | TraceEvent::AccuracyChecked {
                hit: false,
                shown: true,
                ..
            }
            | TraceEvent::SemiInvulnerableDodged { shown: true, .. }
            | TraceEvent::OutOfReach { .. }
            | TraceEvent::HitsCounted { .. }
            | TraceEvent::SubstituteDamaged { .. }
            | TraceEvent::VolatileActivated { .. }
            | TraceEvent::OneHitKnockOut { .. }
            | TraceEvent::PerishCounted { .. }
            | TraceEvent::FieldConditionActivated { .. }
            | TraceEvent::SideConditionActivated { .. }
            | TraceEvent::MoveActivated { .. }
            | TraceEvent::MagnitudeDrawn { .. }
            | TraceEvent::ProtectionLifted { .. }
            | TraceEvent::TerrainActivated { .. }
            | TraceEvent::MovesWhileAsleep { .. }
            | TraceEvent::EntryHazardTriggered {
                kind: SideConditionKind::StickyWeb,
                ..
            }
            | TraceEvent::MoveSnatched { .. }
            | TraceEvent::Instructed { .. }
            | TraceEvent::PledgeWaiting { .. }
            | TraceEvent::PledgeCombined { .. }
            | TraceEvent::QueueChangeRequested {
                request: QueueRequest::Prioritize(_) | QueueRequest::Quash(_),
            }
    ) || matches!(
        event,
        TraceEvent::DamageCalculated { critical, type_effectiveness, shown: true, .. }
            if *critical || effectiveness(*type_effectiveness) != Effectiveness::Neutral
    )
}

/// What a hit's type effectiveness says (Showdown `-supereffective` / `-resisted`).
fn effectiveness(modifier: Fraction) -> Effectiveness {
    match modifier.numerator.cmp(&modifier.denominator) {
        Ordering::Greater => Effectiveness::Super,
        Ordering::Less => Effectiveness::Resisted,
        Ordering::Equal => Effectiveness::Neutral,
    }
}

/// The battle as an event is rendered: the state with its knowledge up to the event (the
/// disclosures pushed before it learned, its own not yet), the rules, the dex; the Pokémon a drag
/// just picked to come in.
pub(crate) struct Renderer<'a> {
    pub(crate) state: &'a BattleState,
    pub(crate) rules: &'a ResolvedRules,
    pub(crate) dex: &'a ResolvedDex,
    pub(crate) dragged: Option<PokemonId>,
    /// Where the Pokémon on the field stand as the event happens (`EventLog`'s account).
    pub(crate) positions: &'a [(PokemonId, PositionId)],
}

impl Renderer<'_> {
    /// `event` as `eye` sees it; `None` where it sees nothing of it.
    pub(crate) fn render(&self, event: &TraceEvent, eye: Eye) -> Option<BattleEvent> {
        let id = |pokemon: &PokemonId| self.id(eye, *pokemon);
        let cause = |source: &EffectSource| self.cause(eye, *source, event);
        let rendered = match event {
            TraceEvent::Upkeep => BattleEvent::TurnEnded,
            TraceEvent::BattleFinished { outcome } => {
                BattleEvent::BattleEnded { outcome: *outcome }
            }

            TraceEvent::MoveUsed {
                actor,
                move_id,
                declared_target,
                called_by,
                own_move,
            } => BattleEvent::MoveUsed {
                user: id(actor),
                move_id: *move_id,
                target: *declared_target,
                called_by: called_by.and_then(|call| self.call(eye, *actor, call, event)),
                own_move: *own_move,
            },
            TraceEvent::BeforeMoveResolved {
                actor,
                own_move,
                result: CanMoveResult::Blocked(reason),
            } => match reason {
                // Gen 7+ `choicelock.onBeforeMove`: a `move` line, `[still]`, then `-fail`.
                BeforeMoveBlockReason::ChoiceLock => BattleEvent::MoveUsed {
                    user: id(actor),
                    move_id: (*own_move)?,
                    target: None,
                    called_by: None,
                    own_move: *own_move,
                },
                // A `cant` naming the action's move (the disclosures' table, `MoveShown`).
                BeforeMoveBlockReason::Disabled
                | BeforeMoveBlockReason::Gravity
                | BeforeMoveBlockReason::Taunt
                | BeforeMoveBlockReason::Imprison
                | BeforeMoveBlockReason::HealBlock => BattleEvent::CantMove {
                    pokemon: id(actor),
                    reason: cant_reason(*reason)?,
                    move_id: *own_move,
                },
                reason => BattleEvent::CantMove {
                    pokemon: id(actor),
                    reason: cant_reason(*reason)?,
                    move_id: None,
                },
            },
            TraceEvent::MoveFailed {
                actor,
                move_id,
                reason,
                named,
                ..
            } => self.move_failed(eye, *actor, *move_id, *reason, *named)?,
            TraceEvent::MovedWithoutPp { actor, move_id } => BattleEvent::CantMove {
                pokemon: id(actor),
                reason: CantReason::NoPp,
                move_id: Some(*move_id),
            },
            TraceEvent::ChargeStarted { actor, move_id } => BattleEvent::MoveCharging {
                user: id(actor),
                move_id: *move_id,
            },
            TraceEvent::FutureAttackForeseen {
                actor,
                target,
                move_id,
            } => BattleEvent::FutureAttackForeseen {
                user: id(actor),
                target: id(target),
                move_id: *move_id,
            },
            TraceEvent::FutureAttackStruck {
                target, move_id, ..
            } => BattleEvent::FutureAttackStruck {
                target: id(target),
                move_id: *move_id,
            },
            // Gen 2's draining move against a Substitute, Gen 2 Swagger against a maxed Attack:
            // a miss (Showdown `-miss`).
            TraceEvent::HitBlocked {
                actor,
                target,
                reason: HitBlockReason::MissesSubstitute | HitBlockReason::MissesMaxedAttack,
                shown: true,
                ..
            } => BattleEvent::Missed {
                user: id(actor),
                target: id(target),
            },
            TraceEvent::HitBlocked {
                actor,
                target,
                move_id,
                reason,
                shown: true,
            } => BattleEvent::MoveBlocked {
                user: id(actor),
                target: id(target),
                move_id: *move_id,
                reason: block_reason(*reason),
            },
            TraceEvent::MoveForewarned {
                holder,
                foe,
                move_id,
                identified: true,
            } => BattleEvent::MoveRevealed {
                pokemon: id(foe),
                move_id: *move_id,
                cause: cause(&EffectSource::Ability {
                    pokemon: *holder,
                    ability: AbilityId::FOREWARN,
                }),
            },
            TraceEvent::MoveSlotsRewritten {
                pokemon,
                move_id,
                by,
                drawn_from,
                ..
            } => BattleEvent::MoveCopied {
                pokemon: id(pokemon),
                move_id: *move_id,
                by: *by,
                drawn_from: drawn_from.map(|from| self.id(eye, from)),
            },
            TraceEvent::MoveReflected { reflector, by } => BattleEvent::MoveReflected {
                pokemon: id(reflector),
                cause: cause(by),
            },
            // A move drawn by an ability or item says so (`-activate|p|ability: Lightning Rod`);
            // one that went to another target for want of its own, or to Follow Me, not.
            TraceEvent::TargetRedirected {
                actor,
                move_id,
                to,
                by: by @ (EffectSource::Ability { .. } | EffectSource::Item { .. }),
                ..
            } => BattleEvent::MoveRedirected {
                user: id(actor),
                move_id: *move_id,
                to: id(to),
                cause: cause(by),
            },
            TraceEvent::PpSpent {
                actor,
                move_id,
                remaining,
            } if self.knows(eye, *actor) => BattleEvent::PpChanged {
                pokemon: id(actor),
                move_id: *move_id,
                remaining: Some(*remaining),
                cause: None,
            },
            // Pressure's PP goes unseen; a Leppa Berry's, Spite's, Grudge's names the move.
            TraceEvent::PpReduced {
                pokemon,
                source: EffectSource::Ability { .. },
                ..
            } if !self.knows(eye, *pokemon) => return None,
            TraceEvent::PpRestored {
                pokemon,
                move_id,
                remaining,
                source,
            }
            | TraceEvent::PpReduced {
                pokemon,
                move_id,
                remaining,
                source,
            } => BattleEvent::PpChanged {
                pokemon: id(pokemon),
                move_id: *move_id,
                remaining: self.knows(eye, *pokemon).then_some(*remaining),
                cause: cause(source),
            },

            TraceEvent::LeadSentOut {
                pokemon,
                position,
                seen_as,
                sighting,
            } => BattleEvent::SwitchedIn {
                pokemon: PokemonAt {
                    pokemon: self.shown_as(eye, *pokemon, *seen_as),
                    at: Some(*position),
                },
                side: self.side(*pokemon),
                details: self.details(eye, *pokemon, *seen_as, sighting),
                kind: SwitchKind::Lead,
            },
            TraceEvent::Switched {
                side,
                position,
                incoming,
                seen_as,
                sighting,
                ..
            } => BattleEvent::SwitchedIn {
                pokemon: PokemonAt {
                    pokemon: self.shown_as(eye, *incoming, *seen_as),
                    at: Some(*position),
                },
                side: *side,
                details: self.details(eye, *incoming, *seen_as, sighting),
                kind: if self.dragged == Some(*incoming) {
                    SwitchKind::Drag
                } else {
                    SwitchKind::Switch
                },
            },
            TraceEvent::LeftTheField {
                pokemon, seen_as, ..
            } => BattleEvent::Left {
                pokemon: PokemonAt {
                    pokemon: self.shown_as(eye, *pokemon, *seen_as),
                    at: self.at(*pokemon),
                },
            },
            TraceEvent::Fainted { pokemon, .. } => BattleEvent::Fainted {
                pokemon: id(pokemon),
            },
            // Off the field, as itself.
            TraceEvent::Revived { pokemon, sighting } => BattleEvent::Revived {
                pokemon: PokemonAt {
                    pokemon: *pokemon,
                    at: None,
                },
                side: self.side(*pokemon),
                hp: self.hp(eye, *pokemon, sighting.hp, sighting.max_hp),
            },
            TraceEvent::IllusionEnded {
                holder,
                disguise,
                sighting,
                ..
            } => BattleEvent::IllusionEnded {
                disguise: PokemonAt {
                    pokemon: *disguise,
                    at: self.at(*holder),
                },
                pokemon: PokemonAt {
                    pokemon: *holder,
                    at: self.at(*holder),
                },
                details: self.details(eye, *holder, *holder, sighting),
            },
            TraceEvent::PositionsSwapped { side, pokemon } => BattleEvent::PositionsSwapped {
                side: *side,
                pokemon: pokemon.map(|pokemon| self.id(eye, pokemon)),
            },
            TraceEvent::DamageApplied {
                target,
                hp_after,
                max_hp,
                source,
                ..
            }
            | TraceEvent::HpCostPaid {
                target,
                hp_after,
                max_hp,
                source,
                ..
            } => BattleEvent::Damaged {
                pokemon: id(target),
                hp: self.hp(eye, *target, *hp_after, *max_hp),
                cause: cause(source),
            },
            // Regenerator heals in silence as its holder leaves.
            TraceEvent::HealApplied {
                target,
                source:
                    EffectSource::Ability {
                        ability: AbilityId::REGENERATOR,
                        ..
                    },
                ..
            } if !self.knows(eye, *target) => return None,
            // A Dynamax's HP comes as a silent heal (`-heal|p|…|[silent]`), its max HP with it.
            TraceEvent::HealApplied {
                target,
                hp_after,
                max_hp,
                source,
                ..
            } => BattleEvent::Healed {
                pokemon: id(target),
                hp: self.hp(eye, *target, *hp_after, *max_hp),
                cause: cause(source),
            },
            TraceEvent::HpSet {
                target,
                hp_after,
                max_hp,
                source,
                ..
            } => BattleEvent::HpSet {
                pokemon: id(target),
                hp: self.hp(eye, *target, *hp_after, *max_hp),
                cause: cause(source),
            },
            TraceEvent::StatusApplied {
                target,
                status,
                source,
            } => BattleEvent::StatusApplied {
                pokemon: id(target),
                status: *status,
                cause: cause(source),
            },
            // A faint takes the status with no line of its own.
            TraceEvent::StatusCured {
                reason: CureReason::Fainted,
                ..
            } => return None,
            // The line names the disguise an Illusion's holder still wears off the field.
            TraceEvent::StatusCured {
                target,
                seen_as,
                status,
                ..
            } => BattleEvent::StatusCured {
                pokemon: PokemonAt {
                    pokemon: self.shown_as(eye, *target, *seen_as),
                    at: self.at(*target),
                },
                status: *status,
            },
            // A refusal whose line names what refused it (`-fail|p|unboost|[from] ability: Clear
            // Body`, `-immune|p|[from] ability: Limber`).
            TraceEvent::StatChangeBlocked {
                target,
                stat,
                shown_by: Some(by),
                ..
            } => BattleEvent::StatChangeBlocked {
                pokemon: id(target),
                stat: *stat,
                cause: cause(by),
            },
            TraceEvent::StatusBlocked {
                target,
                status,
                shown_by: Some(by),
                ..
            } => BattleEvent::StatusBlocked {
                pokemon: id(target),
                status: *status,
                cause: cause(by),
            },
            TraceEvent::VolatileBlocked { target, kind, by } => BattleEvent::VolatileBlocked {
                pokemon: id(target),
                kind: *kind,
                cause: cause(by),
            },
            TraceEvent::TypesChanged {
                pokemon,
                types,
                source,
            } => BattleEvent::TypesChanged {
                pokemon: id(pokemon),
                types: [Some(types.primary), types.secondary],
                cause: cause(source),
            },
            TraceEvent::TypeAdded {
                pokemon,
                type_,
                source,
            } => BattleEvent::TypeAdded {
                pokemon: id(pokemon),
                added: *type_,
                cause: cause(source),
            },
            TraceEvent::StatChanged {
                target,
                stat,
                from,
                to,
                source,
            } => BattleEvent::StatStageChanged {
                pokemon: id(target),
                stat: *stat,
                stage: *to,
                change: to - from,
                cause: cause(source),
            },
            TraceEvent::VolatileStarted { target, kind } => {
                self.volatile_started(eye, *target, *kind)?
            }
            TraceEvent::DynamaxStarted { pokemon } => {
                self.volatile_started(eye, *pokemon, VolatileConditionKind::Dynamax)?
            }
            TraceEvent::DynamaxEnded { pokemon } => BattleEvent::VolatileEnded {
                pokemon: id(pokemon),
                kind: VolatileConditionKind::Dynamax,
            },
            TraceEvent::VolatileEnded { target, kind, seen } => {
                let shown = *seen
                    && !self
                        .rules
                        .conditions
                        .volatile_visibility
                        .ending_unseen
                        .contains(*kind);
                if !shown && !self.knows(eye, *target) {
                    return None;
                }
                BattleEvent::VolatileEnded {
                    pokemon: id(target),
                    kind: *kind,
                }
            }
            // What it hands on of what the observers saw (the client's by kind, R-M10-41).
            TraceEvent::PassedOn {
                from,
                to,
                stages,
                lets_through,
                ..
            } => BattleEvent::VolatilesPassed {
                from: id(from),
                to: id(to),
                stages: *stages,
                kinds: VolatileKinds(*lets_through),
            },
            // Sturdy, a Focus Sash, Endure (the holder's own move) say so; False Swipe's hold
            // (the attacker's) does not.
            TraceEvent::DamageReduced { target, by, .. }
                if matches!(
                    by,
                    EffectSource::Ability { .. }
                        | EffectSource::Item { .. }
                        | EffectSource::Volatile(_)
                ) || matches!(by, EffectSource::Move { pokemon, .. } if pokemon == target) =>
            {
                BattleEvent::Endured {
                    pokemon: id(target),
                    cause: cause(by),
                }
            }
            TraceEvent::DragOutBlocked { target, by } => BattleEvent::DragBlocked {
                pokemon: id(target),
                cause: cause(by),
            },

            // The moves it took are seen by its side and the side of the one it copied, which
            // knows them (DESIGN.md §47.0 item 13).
            TraceEvent::Transformed {
                user,
                into,
                by,
                copied,
            } => BattleEvent::Transformed {
                pokemon: id(user),
                into: id(into),
                moves: if self.knows(eye, *user) || self.knows(eye, *into) {
                    *copied
                } else {
                    [None; 4]
                },
                cause: by.and_then(|ability| {
                    cause(&EffectSource::Ability {
                        pokemon: *user,
                        ability,
                    })
                }),
            },
            TraceEvent::FormeChanged {
                pokemon,
                species,
                permanent,
                keeps_ability,
                source,
            } => BattleEvent::FormeChanged {
                pokemon: id(pokemon),
                species: self.species(eye, *pokemon, *species),
                permanent: *permanent,
                keeps_ability: *keeps_ability,
                cause: cause(source),
            },
            // A forme going back as its Pokémon faints (`formeRegression`): its details since;
            // nothing shows of its ability.
            TraceEvent::FormeRegressed { pokemon, species } => BattleEvent::FormeChanged {
                pokemon: id(pokemon),
                species: self.species(eye, *pokemon, *species),
                permanent: true,
                keeps_ability: true,
                cause: None,
            },
            TraceEvent::MegaEvolved {
                pokemon,
                species,
                ultra,
                item,
            } => BattleEvent::MegaEvolved {
                pokemon: id(pokemon),
                species: *species,
                ultra: *ultra,
                stone: *item,
            },
            TraceEvent::Terastallized { pokemon, tera_type } => BattleEvent::Terastallized {
                pokemon: id(pokemon),
                tera_type: *tera_type,
            },
            TraceEvent::ZPower {
                actor,
                z_move,
                crystal,
                ..
            } => BattleEvent::ZPowered {
                pokemon: id(actor),
                z_move: *z_move,
                crystal: *crystal,
            },

            TraceEvent::AbilityActivated { source, ability } => BattleEvent::AbilityShown {
                pokemon: id(source),
                ability: *ability,
            },
            TraceEvent::DancerActivated { dancer, .. } => BattleEvent::AbilityShown {
                pokemon: id(dancer),
                ability: AbilityId::DANCER,
            },
            // A Transform's copy is told by the Transform, to the sides that know either.
            TraceEvent::AbilityChanged {
                line: AbilityChangeLine::Copied,
                pokemon,
                ..
            } if !self.knows(eye, *pokemon) => return None,
            TraceEvent::AbilityChanged {
                pokemon,
                from,
                to,
                line,
            } => BattleEvent::AbilityChanged {
                pokemon: id(pokemon),
                ability: *to,
                // The line names the one it replaced; a forme's is its own from then on.
                previous: matches!(line, AbilityChangeLine::Named { .. }).then_some(*from),
                // The one whose ability it took (Role Play's target, Mummy's holder) has it.
                cause: match line {
                    AbilityChangeLine::Named {
                        source: Some(source),
                    } => cause(&EffectSource::Ability {
                        pokemon: *source,
                        ability: *to,
                    }),
                    _ => None,
                },
            },
            TraceEvent::AbilitiesSwapped {
                source,
                target,
                named,
            } => BattleEvent::AbilitiesSwapped {
                source: id(source),
                target: id(target),
                abilities: *named,
            },
            TraceEvent::ItemActivated { holder, item } => BattleEvent::ItemActivated {
                pokemon: id(holder),
                item: *item,
            },
            // Gen 4-5 Frisk among two foes names no holder: the frisker's ability alone shows.
            TraceEvent::ItemRevealed {
                holder,
                item,
                by,
                identified,
            } => {
                let frisk = EffectSource::Ability {
                    pokemon: *by,
                    ability: AbilityId::FRISK,
                };
                if *identified || self.knows(eye, *holder) {
                    BattleEvent::ItemShown {
                        pokemon: id(holder),
                        item: *item,
                        cause: cause(&frisk),
                    }
                } else {
                    BattleEvent::AbilityShown {
                        pokemon: id(by),
                        ability: AbilityId::FRISK,
                    }
                }
            }
            TraceEvent::ItemAnnounced { holder, item, by } => BattleEvent::ItemShown {
                pokemon: id(holder),
                item: *item,
                cause: by.and_then(|by| cause(&by)),
            },
            TraceEvent::ItemRestored {
                holder,
                item,
                source,
            } => BattleEvent::ItemGained {
                pokemon: id(holder),
                item: *item,
                cause: cause(source),
            },
            // An item changing hands unannounced (Sticky Barb, a swap's takes and a refused one's
            // put-backs) shows nothing (R-M10-40): seen only by an eye that knows every side in
            // it; a side learns its own Pokémon's item from its next state.
            TraceEvent::ItemReceived {
                receiver,
                item,
                from,
                seen,
            } if *seen || (self.knows(eye, *receiver) && self.knows(eye, *from)) => {
                BattleEvent::ItemGained {
                    pokemon: id(receiver),
                    item: *item,
                    cause: None,
                }
            }
            TraceEvent::ItemConsumed { holder, item, seen }
                if *seen || self.knows(eye, *holder) =>
            {
                BattleEvent::ItemRemoved {
                    pokemon: id(holder),
                    item: *item,
                    how: ItemLoss::Consumed,
                }
            }
            TraceEvent::ItemEaten { holder, item } => BattleEvent::ItemRemoved {
                pokemon: id(holder),
                item: *item,
                how: ItemLoss::Eaten,
            },
            TraceEvent::ItemTaken {
                holder,
                item,
                taker,
                seen,
                ..
            } if *seen || (self.knows(eye, *holder) && self.knows(eye, *taker)) => {
                BattleEvent::ItemRemoved {
                    pokemon: id(holder),
                    item: *item,
                    how: ItemLoss::Taken { by: id(taker) },
                }
            }
            TraceEvent::ItemSwappedAway { holder, item } => BattleEvent::ItemRemoved {
                pokemon: id(holder),
                item: *item,
                how: ItemLoss::SwappedAway,
            },

            TraceEvent::WeatherChanged { to, .. } => BattleEvent::WeatherChanged { weather: *to },
            TraceEvent::WeatherUpkeep { weather, .. } => {
                BattleEvent::WeatherContinues { weather: *weather }
            }
            TraceEvent::TerrainChanged { to, .. } => BattleEvent::TerrainChanged { terrain: *to },
            // Echoed Voice's count is one Showdown keeps without a word, as the views do.
            TraceEvent::FieldConditionStarted {
                kind: FieldConditionKind::EchoedVoice,
            }
            | TraceEvent::FieldConditionEnded {
                kind: FieldConditionKind::EchoedVoice,
            } => return None,
            TraceEvent::FieldConditionStarted { kind } => {
                BattleEvent::FieldConditionStarted { kind: *kind }
            }
            TraceEvent::FieldConditionEnded { kind } => {
                BattleEvent::FieldConditionEnded { kind: *kind }
            }
            TraceEvent::SideConditionStarted { side, kind } => BattleEvent::SideConditionStarted {
                side: *side,
                kind: *kind,
            },
            TraceEvent::SideConditionLayered { side, kind, layers } => {
                BattleEvent::SideConditionLayered {
                    side: *side,
                    kind: *kind,
                    layers: *layers,
                }
            }
            TraceEvent::SideConditionEnded { side, kind } => BattleEvent::SideConditionEnded {
                side: *side,
                kind: *kind,
            },
            TraceEvent::SideConditionsSwapped => BattleEvent::SideConditionsSwapped,
            // A miss (Showdown `-miss`): the accuracy roll, or a target out of reach.
            TraceEvent::AccuracyChecked {
                actor,
                target,
                hit: false,
                shown: true,
                ..
            }
            | TraceEvent::SemiInvulnerableDodged {
                actor,
                target,
                shown: true,
                ..
            }
            | TraceEvent::OutOfReach { actor, target, .. } => BattleEvent::Missed {
                user: id(actor),
                target: id(target),
            },
            // A hit's word as its damage is reckoned: its effectiveness, a critical hit — in one
            // event, the order of Showdown's lines being the generation's.
            TraceEvent::DamageCalculated {
                target,
                critical,
                type_effectiveness,
                shown: true,
                ..
            } => {
                let effectiveness = effectiveness(*type_effectiveness);
                if !*critical && effectiveness == Effectiveness::Neutral {
                    return None;
                }
                BattleEvent::HitResult {
                    target: id(target),
                    critical: *critical,
                    effectiveness,
                }
            }
            TraceEvent::HitsCounted { target, hits, .. } => BattleEvent::HitCount {
                target: id(target),
                hits: *hits,
            },
            TraceEvent::FieldConditionActivated { pokemon, kind } => {
                BattleEvent::FieldConditionActivated {
                    pokemon: id(pokemon),
                    kind: *kind,
                }
            }
            TraceEvent::MoveActivated {
                pokemon,
                move_id,
                of,
            } => BattleEvent::MoveActivated {
                pokemon: id(pokemon),
                move_id: *move_id,
                // A benched Beat Up member is named to its own side only.
                of: of
                    .filter(|of| self.knows(eye, *of) || self.at(*of).is_some())
                    .map(|of| id(&of)),
            },
            // Asleep, it goes ahead with Snore or Sleep Talk (`cant|p|slp`, then the move).
            TraceEvent::MovesWhileAsleep { actor } => BattleEvent::CantMove {
                pokemon: id(actor),
                reason: CantReason::Sleep,
                move_id: None,
            },
            TraceEvent::TerrainActivated { pokemon, terrain } => BattleEvent::TerrainActivated {
                pokemon: id(pokemon),
                terrain: *terrain,
            },
            TraceEvent::ProtectionLifted { target, move_id } => BattleEvent::ProtectionLifted {
                pokemon: id(target),
                move_id: *move_id,
            },
            TraceEvent::MagnitudeDrawn { pokemon, magnitude } => BattleEvent::MagnitudeDrawn {
                pokemon: id(pokemon),
                magnitude: *magnitude,
            },
            TraceEvent::SideConditionActivated { pokemon, kind } => {
                BattleEvent::SideConditionActivated {
                    pokemon: id(pokemon),
                    kind: *kind,
                }
            }
            // The web's line, before the drop (the other hazards' are their damage and status).
            TraceEvent::EntryHazardTriggered {
                target,
                kind: SideConditionKind::StickyWeb,
                ..
            } => BattleEvent::SideConditionActivated {
                pokemon: id(target),
                kind: SideConditionKind::StickyWeb,
            },
            TraceEvent::PerishCounted { pokemon, count } => BattleEvent::PerishCount {
                pokemon: id(pokemon),
                count: *count,
            },
            TraceEvent::OneHitKnockOut { target, .. } => {
                BattleEvent::OneHitKo { target: id(target) }
            }
            TraceEvent::VolatileActivated { pokemon, kind } => BattleEvent::VolatileActivated {
                pokemon: id(pokemon),
                kind: *kind,
            },
            TraceEvent::SubstituteDamaged { target, broken, .. } => BattleEvent::SubstituteHit {
                pokemon: id(target),
                broken: *broken,
            },
            TraceEvent::MoveSnatched {
                snatcher,
                from,
                move_id,
            } => BattleEvent::MoveSnatched {
                pokemon: id(snatcher),
                from: id(from),
                move_id: *move_id,
            },
            TraceEvent::Instructed {
                target,
                instructor,
                move_id,
            } => BattleEvent::Instructed {
                pokemon: id(target),
                by: id(instructor),
                move_id: *move_id,
            },
            TraceEvent::PledgeWaiting { waiting, move_id } => BattleEvent::PledgeWaiting {
                pokemon: id(waiting),
                move_id: *move_id,
            },
            TraceEvent::PledgeCombined { move_id, .. } => {
                BattleEvent::PledgesCombined { move_id: *move_id }
            }
            // After You and Quash (the queue's own reorderings, Round's, say nothing).
            TraceEvent::QueueChangeRequested {
                request: QueueRequest::Prioritize(pokemon),
            } => BattleEvent::OrderChanged {
                pokemon: id(pokemon),
                to: TurnOrder::Next,
            },
            TraceEvent::QueueChangeRequested {
                request: QueueRequest::Quash(pokemon),
            } => BattleEvent::OrderChanged {
                pokemon: id(pokemon),
                to: TurnOrder::Last,
            },
            _ => return None,
        };
        debug_assert!(noted(event), "{event:?} rendered, not noted");
        Some(rendered)
    }

    fn move_failed(
        &self,
        eye: Eye,
        actor: PokemonId,
        move_id: MoveId,
        reason: MoveFailReason,
        named: PokemonId,
    ) -> Option<BattleEvent> {
        let user = self.id(eye, actor);
        let on = self.id(eye, named);
        let failed = |reason| BattleEvent::MoveFailed {
            user,
            move_id,
            reason,
            on,
        };
        Some(match reason {
            // The `-fail` after a Choice lock's `move` line.
            MoveFailReason::BeforeMove(BeforeMoveBlockReason::ChoiceLock) => {
                failed(FailReason::Failed)
            }
            // A `cant` past BeforeMove (Focus Punch's lost focus), or one that stopped a dance
            // (the log drops the one a BeforeMove verdict already rendered).
            MoveFailReason::BeforeMove(reason) => BattleEvent::CantMove {
                pokemon: user,
                reason: cant_reason(reason)?,
                move_id: (reason == BeforeMoveBlockReason::LostFocus).then_some(move_id),
            },
            MoveFailReason::NoPp => BattleEvent::CantMove {
                pokemon: user,
                reason: CantReason::NoPp,
                move_id: Some(move_id),
            },
            MoveFailReason::NoLegalTarget => failed(FailReason::NoTarget),
            MoveFailReason::NoEffect | MoveFailReason::Condition(_) => failed(FailReason::Failed),
            MoveFailReason::FullHp => failed(FailReason::FullHp),
            MoveFailReason::Ability { holder, ability } => failed(FailReason::Ability {
                holder: self.id(eye, holder),
                ability,
            }),
            MoveFailReason::Weather(weather) => failed(FailReason::Weather(weather)),
            MoveFailReason::Powder => failed(FailReason::Powder),
            // Bide storing (`-activate|p|move: Bide`, E5d); its release is the volatile's end.
            MoveFailReason::Bide { released: false } => BattleEvent::VolatileActivated {
                pokemon: user,
                kind: VolatileConditionKind::Bide,
            },
            // Gen 1's zero-damage miss is the accuracy's (E5a).
            MoveFailReason::Bide { released: true }
            | MoveFailReason::ZeroDamage
            | MoveFailReason::Desync
            | MoveFailReason::Unsupported => return None,
        })
    }

    fn volatile_started(
        &self,
        eye: Eye,
        pokemon: PokemonId,
        kind: VolatileConditionKind,
    ) -> Option<BattleEvent> {
        let lasts = if self.knows(eye, pokemon) {
            Lasts::UntilEnded
        } else if self.volatile_unseen(kind) {
            return None;
        } else {
            self.lasts(kind)
        };
        Some(BattleEvent::VolatileStarted {
            pokemon: self.id(eye, pokemon),
            kind,
            lasts,
        })
    }

    /// `pokemon`'s HP as `eye` sees it: exactly where it knows the side, else as the format
    /// shares it.
    fn hp(&self, eye: Eye, pokemon: PokemonId, hp: u16, max: u16) -> Hp {
        if self.knows(eye, pokemon) {
            return Hp::Exact { hp, max };
        }
        view::shared_hp(self.rules.hp_report, hp, max)
    }

    /// The Pokémon `eye` sees coming in: `pokemon` itself where it knows the side, else
    /// `seen_as`, the disguise its Illusion shows.
    fn shown_as(&self, eye: Eye, pokemon: PokemonId, seen_as: PokemonId) -> PokemonId {
        if self.knows(eye, pokemon) {
            pokemon
        } else {
            seen_as
        }
    }

    /// `pokemon`'s details as `eye` sees it come into view (`sighting`), as `seen_as`: the
    /// disguise's species and gender, its own level, HP, status and Tera.
    fn details(
        &self,
        eye: Eye,
        pokemon: PokemonId,
        seen_as: PokemonId,
        sighting: &Sighting,
    ) -> Details {
        let shown = self.shown_as(eye, pokemon, seen_as);
        let species = if shown == pokemon {
            sighting.species
        } else {
            self.state.pokemon(shown).and_then(engine::species_of)
        };
        Details {
            species: species.map(|species| self.species(eye, pokemon, species)),
            level: sighting.level,
            gender: self
                .state
                .pokemon(shown)
                .map_or(Gender::Genderless, |shown| shown.gender),
            hp: self.hp(eye, pokemon, sighting.hp, sighting.max_hp),
            status: sighting.status,
            terastallized: sighting.terastallized,
        }
    }

    /// What called a move (`[from]`): the caller is its user's.
    fn call(
        &self,
        eye: Eye,
        user: PokemonId,
        call: CallSource,
        event: &TraceEvent,
    ) -> Option<Cause> {
        let source = match call {
            CallSource::Move(move_id) => EffectSource::Move {
                pokemon: user,
                move_id,
            },
            CallSource::Ability(ability) => EffectSource::Ability {
                pokemon: user,
                ability,
            },
        };
        self.cause(eye, source, event)
    }

    /// `pokemon`'s side (P1's for one not in the battle, which no event names).
    fn side(&self, pokemon: PokemonId) -> SideId {
        self.state
            .pokemon(pokemon)
            .map_or(SideId::P1, |holder| holder.side)
    }

    /// Whether `eye` knows `pokemon`'s side in full.
    fn knows(&self, eye: Eye, pokemon: PokemonId) -> bool {
        self.state
            .pokemon(pokemon)
            .is_some_and(|holder| eye.knows(holder.side))
    }

    /// `pokemon` as `eye` sees it, and where it stands.
    fn id(&self, eye: Eye, pokemon: PokemonId) -> PokemonAt {
        PokemonAt {
            pokemon: self.shown_id(eye, pokemon),
            at: self.at(pokemon),
        }
    }

    /// `pokemon`'s id as `eye` sees it: an Illusion's disguise, where the eye does not know its
    /// side.
    fn shown_id(&self, eye: Eye, pokemon: PokemonId) -> PokemonId {
        if self.knows(eye, pokemon) {
            return pokemon;
        }
        self.state.knowledge.seen_as(pokemon).unwrap_or(pokemon)
    }

    /// Where `pokemon` stands as the event happens; none off the field.
    fn at(&self, pokemon: PokemonId) -> Option<PositionId> {
        self.positions
            .iter()
            .find(|(standing, _)| *standing == pokemon)
            .map(|(_, position)| *position)
    }

    /// `species` as `eye` sees `pokemon` take it: a forme its details hide as its base species,
    /// where the eye does not know its side (`PokemonView::species`).
    fn species(&self, eye: Eye, pokemon: PokemonId, species: SpeciesId) -> SpeciesId {
        if self.knows(eye, pokemon) {
            return species;
        }
        self.dex
            .species_by_id(species)
            .map_or(species, |resolved| self.dex.shown_species(resolved).id)
    }

    /// What `source` shows `eye` of where an event came from: an ability or an item named where
    /// the eye knows the side, the event shows it or the battle has (its disclosures, §47.0
    /// item 12); nothing for the rules' own.
    fn cause(&self, eye: Eye, source: EffectSource, event: &TraceEvent) -> Option<Cause> {
        Some(match source {
            EffectSource::Ability { pokemon, ability } => {
                if !self.knows(eye, pokemon) && !self.ability_shown(eye, pokemon, ability, event) {
                    return None;
                }
                Cause::Ability {
                    pokemon: self.id(eye, pokemon),
                    ability,
                }
            }
            EffectSource::Item { pokemon, item } => {
                if !self.knows(eye, pokemon) && !self.item_shown(eye, pokemon, item, event) {
                    return None;
                }
                Cause::Item {
                    pokemon: self.id(eye, pokemon),
                    item,
                }
            }
            EffectSource::Move { pokemon, move_id } => Cause::Move {
                user: self.id(eye, pokemon),
                move_id,
            },
            EffectSource::Status(status) => Cause::Status(status),
            EffectSource::Volatile(kind) => Cause::Volatile(kind),
            EffectSource::SideCondition(kind) => Cause::SideCondition(kind),
            EffectSource::Weather(weather) => Cause::Weather(weather),
            EffectSource::Terrain(terrain) => Cause::Terrain(terrain),
            EffectSource::Rule => return None,
        })
    }

    fn ability_shown(
        &self,
        eye: Eye,
        pokemon: PokemonId,
        ability: AbilityId,
        event: &TraceEvent,
    ) -> bool {
        let disclosed = event.disclosures().into_iter().flatten().any(|disclosure| {
            matches!(disclosure, Disclosure::AbilityShown(shown, named)
                if shown == pokemon && named == ability)
        });
        disclosed
            || self
                .state
                .knowledge
                .revealed(self.shown_id(eye, pokemon))
                .ability()
                == Some(ability)
    }

    fn item_shown(&self, eye: Eye, pokemon: PokemonId, item: ItemId, event: &TraceEvent) -> bool {
        let disclosed = event.disclosures().into_iter().flatten().any(|disclosure| {
            matches!(disclosure, Disclosure::ItemShown(shown, named) | Disclosure::ItemActed(shown, named)
                if shown == pokemon && named == item)
        });
        disclosed
            || self
                .state
                .knowledge
                .revealed(self.shown_id(eye, pokemon))
                .item()
                == Some(Some(item))
    }

    /// Whether the observers see nothing of `kind` start (the battle's counters and locks, a
    /// generation's silent ones).
    fn volatile_unseen(&self, kind: VolatileConditionKind) -> bool {
        self.rules
            .conditions
            .volatile_visibility
            .unseen
            .contains(kind)
    }

    /// How long the observers see `kind` last, by its generation's lines.
    fn lasts(&self, kind: VolatileConditionKind) -> Lasts {
        let visibility = &self.rules.conditions.volatile_visibility;
        if visibility.until_it_acts.contains(kind) {
            Lasts::UntilItActs
        } else if visibility.for_the_turn.contains(kind) {
            Lasts::ForTheTurn
        } else if visibility.ending_unseen.contains(kind) {
            Lasts::UntilItLeaves
        } else {
            Lasts::UntilEnded
        }
    }
}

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

/// The `cant` a BeforeMove verdict prints; `None` for the silent ones (Sky Drop's carried
/// Pokémon, Commander's Tatsugiri, a confused Pokémon's self-hit, the turn it wakes).
fn cant_reason(reason: BeforeMoveBlockReason) -> Option<CantReason> {
    Some(match reason {
        BeforeMoveBlockReason::Sleep => CantReason::Sleep,
        BeforeMoveBlockReason::Freeze => CantReason::Freeze,
        BeforeMoveBlockReason::Paralysis => CantReason::Paralysis,
        BeforeMoveBlockReason::Flinch => CantReason::Flinch,
        BeforeMoveBlockReason::Recharge => CantReason::Recharge,
        BeforeMoveBlockReason::Disabled => CantReason::Disabled,
        BeforeMoveBlockReason::Gravity => CantReason::Gravity,
        BeforeMoveBlockReason::Taunt => CantReason::Taunt,
        BeforeMoveBlockReason::Imprison => CantReason::Imprison,
        BeforeMoveBlockReason::HealBlock => CantReason::HealBlock,
        BeforeMoveBlockReason::ThroatChop => CantReason::ThroatChop,
        BeforeMoveBlockReason::Attract => CantReason::Attract,
        BeforeMoveBlockReason::PartiallyTrapped => CantReason::PartiallyTrapped,
        BeforeMoveBlockReason::LostFocus => CantReason::LostFocus,
        BeforeMoveBlockReason::Truant => CantReason::Truant,
        BeforeMoveBlockReason::VolatileRule => CantReason::Other,
        BeforeMoveBlockReason::ChoiceLock
        | BeforeMoveBlockReason::WakingTurn
        | BeforeMoveBlockReason::Confusion
        | BeforeMoveBlockReason::SkyDropped
        | BeforeMoveBlockReason::Commanding => return None,
    })
}

fn block_reason(reason: HitBlockReason) -> BlockReason {
    match reason {
        HitBlockReason::TypeImmunity | HitBlockReason::Airborne => BlockReason::Immune,
        HitBlockReason::Protect => BlockReason::Protected,
        HitBlockReason::Ability(ability) => BlockReason::Ability(ability),
        HitBlockReason::Item(item) => BlockReason::Item(item),
        HitBlockReason::Substitute | HitBlockReason::MissesSubstitute => BlockReason::Substitute,
        HitBlockReason::WideGuard => BlockReason::WideGuard,
        HitBlockReason::QuickGuard => BlockReason::QuickGuard,
        HitBlockReason::CraftyShield => BlockReason::CraftyShield,
        HitBlockReason::MatBlock => BlockReason::MatBlock,
        HitBlockReason::Powder => BlockReason::Powder,
        HitBlockReason::Ohko => BlockReason::Ohko,
        HitBlockReason::HealBlock => BlockReason::HealBlock,
        HitBlockReason::PsychicTerrain => BlockReason::PsychicTerrain,
        HitBlockReason::MoveImmunity => BlockReason::Immune,
        HitBlockReason::MoveRule => BlockReason::Other,
        HitBlockReason::MissesMaxedAttack => BlockReason::Other,
    }
}
