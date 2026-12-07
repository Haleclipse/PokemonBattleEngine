//! Declarative status primaries (DESIGN.md §15.2): one mutation request per target.

use crate::dex::{FollowUp, ResolvedMove, StatusMoveEffect};
use crate::ids::PokemonId;
use crate::state::VolatileConditionKind;

use crate::engine::{BattleContext, EffectSource, MoveFailReason};

use super::{HitOutcome, MovePipeline};

/// How Showdown reports a status primary that did nothing to a target (R-M11-294): the reason,
/// whether a line says so, and the Pokémon it names. The batch pushes it — from Gen 4 a move's
/// targets share one `-fail`.
#[derive(Debug, Clone, Copy)]
pub(super) struct StatusFailLine {
    pub(super) reason: MoveFailReason,
    pub(super) shown: bool,
    pub(super) named: PokemonId,
    /// The target's own line, not the move's failure: a heal's at full HP, one naming the
    /// target, `setStatus`'s for a status held already. A spread move's targets each say theirs;
    /// the move's own `-fail` is one for them all (Gen 4+).
    pub(super) own: bool,
}

impl<'a> MovePipeline<'a> {
    /// Status-move primary for one target that passed the hit gate. Every branch goes through
    /// the corresponding mutation request, so immunities and "no change" are reported by the
    /// request's own pipeline (StatusBlocked, NoChange, FullHp).
    ///
    /// The flag is whether the move reached the target even though it did nothing there: a
    /// Heal Block on a target already under one fails (`-fail`), yet its `onRestart` returns
    /// nothing, so `addVolatile` succeeds and the target counts as hit (`gotAttacked`,
    /// which Gen 4's Mirror Move answers; pokeplatinum's `moveCopied` likewise records any move
    /// whose attack message was shown, R-M8-108).
    pub(super) fn apply_status_primary(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
        effect: &StatusMoveEffect,
    ) -> (HitOutcome, bool, Option<StatusFailLine>) {
        let source = EffectSource::Move {
            pokemon: actor,
            move_id: move_def.id,
        };
        // A heal's share of the target (Showdown `moveData.heal`, Heal Pulse, Floral Healing):
        // of its `baseMaxhp`, which a Dynamax does not double.
        let max_hp = self.state.pokemon(target).map_or(0, |p| p.base_max_hp());
        let sun = crate::engine::weather_for(self.state, self.rules, actor)
            == Some(crate::state::WeatherKind::Sun);
        let field_terrain = self.state.field.terrain.map(|terrain| terrain.kind);
        let weather_heal = match effect {
            StatusMoveEffect::WeatherHeal(heal) => {
                crate::engine::weather_heal_amount(self.state, self.rules, target, *heal)
            }
            _ => 0,
        };
        // Gen 1's Hyper Beam sleep bug: the sleep overwrites any other status (the gen1
        // `setStatus`, without undoing its stat cut) and, once it takes, clears the recharge.
        let recharge_bug =
            crate::engine::recharge_sleep_bug(self.state, self.rules, target, move_def);
        let overwrites = recharge_bug
            && self.state.pokemon(target).is_some_and(|pokemon| {
                pokemon
                    .status
                    .is_some_and(|s| s.kind != crate::state::NonVolatileStatus::Sleep)
            });
        // Showdown `failencore` on the target's last move (Encore itself, Transform …), and its
        // `move.isZ || move.isMax` (a Z-Move or Max Move cannot be encored, DESIGN.md §44.4).
        // A Max Move is read through its `baseMove` first (`encore`'s `move.isMax &&
        // move.baseMove`, §44.5), so a Dynamaxed target's base move is what is encored.
        let last_move_fails_encore = self
            .state
            .pokemon(target)
            .and_then(|p| p.last_move_encore_resolved())
            .and_then(|last| self.dex.move_by_id(last))
            .is_some_and(|last| last.flags.fail_encore || last.z_crystal.is_some() || last.is_max)
            // A status move used as a Z-Move (`isZ` on its own id, R-M9-36).
            || self.state.pokemon(target).is_some_and(|p| p.last_move_z);
        // Gen 2's Substitute lets Swagger's Attack boost through and drops its confusion (the
        // gen2 `substitute` deletes `volatileStatus` for Swagger by id).
        let follow_up_dropped = self.rules.conditions.substitute_gen2_quirks
            && move_def.behavior.boosts_through_gen2_substitute
            && self
                .state
                .pokemon(target)
                .is_some_and(|p| p.volatiles.contains(VolatileConditionKind::Substitute));
        let failed_stages_end_the_move = self.rules.stats.failed_stages_end_the_move;
        // What the target held before, which says how a failure here is reported (R-M11-294).
        let status_before = self
            .state
            .pokemon(target)
            .and_then(|p| p.status.map(|status| status.kind));
        let user_status_before = self
            .state
            .pokemon(actor)
            .and_then(|p| p.status.map(|status| status.kind));
        let full_hp_before = self.state.pokemon(target).is_some_and(|p| p.hp >= p.max_hp);
        let mut restarted = false;
        // A refusal that said why on its own line and returned `null` (an ability's, Safeguard's,
        // a terrain's): the move writes no `-fail` of its own.
        let mut refused_quietly = false;
        // Whether a `StagesThen`'s stages moved.
        let mut stages_moved = true;
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace).with_dex(self.dex);
        let applied = match effect {
            // Gen 1 Roar / Whirlwind: the move goes through and does nothing (no `-fail`).
            StatusMoveEffect::Inert => true,
            StatusMoveEffect::SetStatus(status) => {
                let result = if overwrites {
                    ctx.replace_status(target, *status, source)
                } else {
                    ctx.try_set_carried_status(target, *status, source)
                };
                let applied = matches!(result, crate::engine::StatusApplyResult::Applied { .. });
                if applied && recharge_bug {
                    ctx.end_volatile(target, VolatileConditionKind::MustRecharge);
                }
                applied
            }
            StatusMoveEffect::StatStages(stages) => {
                // Growth (Showdown `onModifyMove`): doubled in sun.
                let factor = if move_def.behavior.sun_doubles_boosts && sun {
                    2
                } else {
                    1
                };
                let changed = ctx.try_change_stat_stages(
                    target,
                    source,
                    crate::engine::StatChangeCause::Move,
                    stages.iter().map(|(stat, delta)| (*stat, *delta * factor)),
                );
                if changed {
                    self.cut_foe_status_stats_again(actor);
                }
                changed
            }
            StatusMoveEffect::StagesThen(stages, follow_up) => {
                let changed = ctx.try_change_stat_stages(
                    target,
                    source,
                    crate::engine::StatChangeCause::Move,
                    stages.iter().copied(),
                );
                stages_moved = changed;
                let followed = match follow_up {
                    // Gen 1: stages that changed nothing fail the move before what follows them
                    // (`StatRules::failed_stages_end_the_move`, R-M11-106).
                    _ if !changed && failed_stages_end_the_move => false,
                    // A status that does not take fails the move on this target, the stages
                    // staying changed.
                    FollowUp::Status(status) => matches!(
                        ctx.try_set_carried_status(target, *status, source),
                        crate::engine::StatusApplyResult::Applied { .. }
                    ),
                    FollowUp::Volatile(VolatileConditionKind::Confusion) if !follow_up_dropped => {
                        let result = ctx.try_set_confusion_by_status_move(target, actor);
                        refused_quietly |=
                            result == Err(crate::engine::ConditionApplyError::Immune);
                        let confused = result.is_ok();
                        ctx.confusion_move_hit(target);
                        confused || changed
                    }
                    FollowUp::Volatile(
                        kind @ (VolatileConditionKind::TarShot
                        | VolatileConditionKind::DefenseCurl
                        | VolatileConditionKind::Minimize),
                    ) => ctx.set_marker_volatile(target, *kind).is_ok() || changed,
                    FollowUp::Volatile(VolatileConditionKind::Charge) => {
                        ctx.charge(target);
                        true
                    }
                    FollowUp::Volatile(_) => changed,
                };
                // Gen 1 (Showdown `moveHit`): the user's foe, if paralysed or burned, is cut
                // again — after the boost, as the follow-up never gives it a status (Swagger's
                // confusion is not one), so its place does not change what it reads.
                if changed {
                    self.cut_foe_status_stats_again(actor);
                }
                followed
            }
            StatusMoveEffect::Volatile(VolatileConditionKind::Confusion) => {
                let result = ctx.try_set_confusion_by_status_move(target, actor);
                refused_quietly |= result == Err(crate::engine::ConditionApplyError::Immune);
                let confused = result.is_ok();
                ctx.confusion_move_hit(target);
                confused
            }
            StatusMoveEffect::Volatile(VolatileConditionKind::AquaRing) => ctx
                .set_marker_volatile(target, VolatileConditionKind::AquaRing)
                .is_ok(),
            StatusMoveEffect::Volatile(VolatileConditionKind::FocusEnergy) => {
                ctx.set_focus_energy(target).is_ok()
            }
            StatusMoveEffect::Volatile(VolatileConditionKind::DragonCheer) => {
                ctx.set_dragon_cheer(target).is_ok()
            }
            StatusMoveEffect::Volatile(VolatileConditionKind::Charge) => {
                ctx.charge(target);
                true
            }
            StatusMoveEffect::Volatile(VolatileConditionKind::Powder) => ctx
                .set_marker_volatile(target, VolatileConditionKind::Powder)
                .is_ok(),
            StatusMoveEffect::Volatile(VolatileConditionKind::LaserFocus) => {
                ctx.set_laser_focus(target);
                true
            }
            StatusMoveEffect::Volatile(kind @ VolatileConditionKind::Taunt) => {
                let result = ctx.set_taunt(target);
                set_or_refused(&mut ctx, target, *kind, result, &mut refused_quietly)
            }
            StatusMoveEffect::Volatile(kind @ VolatileConditionKind::Torment) => {
                let result = ctx.set_torment(target);
                set_or_refused(&mut ctx, target, *kind, result, &mut refused_quietly)
            }
            StatusMoveEffect::Volatile(VolatileConditionKind::Imprison) => ctx
                .set_imprison(target, move_def.behavior.imprison_needs_shared_move)
                .is_ok(),
            StatusMoveEffect::Volatile(kind @ VolatileConditionKind::Encore) => {
                let result = ctx.set_encore(target, last_move_fails_encore);
                set_or_refused(&mut ctx, target, *kind, result, &mut refused_quietly)
            }
            StatusMoveEffect::Volatile(kind @ VolatileConditionKind::Attract) => {
                let result = ctx.set_attract(target, actor);
                set_or_refused(&mut ctx, target, *kind, result, &mut refused_quietly)
            }
            StatusMoveEffect::Volatile(kind @ VolatileConditionKind::Yawn) => {
                let result = ctx.set_yawn(target, actor);
                set_or_refused(&mut ctx, target, *kind, result, &mut refused_quietly)
            }
            StatusMoveEffect::Volatile(VolatileConditionKind::Nightmare) => {
                ctx.set_nightmare(target).is_ok()
            }
            StatusMoveEffect::Volatile(VolatileConditionKind::Embargo) => {
                ctx.set_embargo(target).is_ok()
            }
            StatusMoveEffect::Volatile(VolatileConditionKind::GastroAcid) => {
                ctx.set_gastro_acid(target).is_ok()
            }
            StatusMoveEffect::Volatile(VolatileConditionKind::HealBlock) => match ctx
                .set_heal_block(
                    target,
                    crate::effects::moves::heal_block_turns(&move_def.behavior),
                ) {
                Ok(()) => true,
                Err(crate::engine::ConditionApplyError::AlreadyActive) => {
                    restarted = true;
                    false
                }
                Err(crate::engine::ConditionApplyError::Immune) => {
                    ctx.announce_volatile_refusal(target, VolatileConditionKind::HealBlock);
                    refused_quietly = true;
                    false
                }
                Err(_) => false,
            },
            // Psycho Shift: the user's status goes to the target (without one, its `onTryHit`
            // fails the move); once it took there, the user is cured (`self`: `selfDrops` skip
            // a target the move failed on). Its `onTryHit` makes the status the move's own
            // (`move.status`): an ability keeping it off says so (R-M11-31).
            StatusMoveEffect::TransferStatus => ctx.status_of(actor).is_some_and(|status| {
                let took = matches!(
                    ctx.try_set_carried_status(target, status, source),
                    crate::engine::StatusApplyResult::Applied { .. }
                );
                if took {
                    ctx.cure_status(actor, crate::engine::CureReason::Move(move_def.id));
                }
                took
            }),
            // Purify: the target's status is cured, then the user heals (rounded up).
            StatusMoveEffect::CureTarget(heal) => {
                let cured = ctx.cure_status(target, crate::engine::CureReason::Move(move_def.id));
                if cured && let Some(user_max_hp) = ctx.max_hp(actor) {
                    let numerator = u32::from(user_max_hp) * u32::from(heal.numerator);
                    let amount = numerator.div_ceil(u32::from(heal.denominator.max(1)));
                    ctx.apply_heal(crate::engine::HealRequest {
                        target: actor,
                        amount: amount.min(u32::from(u16::MAX)) as u16,
                        source,
                        direct: false,
                    });
                }
                cured
            }
            StatusMoveEffect::TargetHeal(heal) => {
                let more = match heal.more_when {
                    crate::effects::moves::TargetHealWhen::UserAbility(ability) => {
                        ctx.ability_of(actor) == Some(ability)
                    }
                    crate::effects::moves::TargetHealWhen::Terrain(terrain) => {
                        field_terrain == Some(terrain)
                    }
                };
                let amount = if more {
                    crate::engine::showdown_modify(u32::from(max_hp), heal.modifier)
                } else {
                    u32::from(max_hp).div_ceil(2)
                };
                let healed = matches!(
                    ctx.apply_heal(crate::engine::HealRequest {
                        target,
                        amount: amount.min(u32::from(u16::MAX)) as u16,
                        source,
                        direct: false,
                    }),
                    crate::engine::HealResult::Applied { .. }
                );
                // `if (success && !target.isAlly(source)) target.staleness = 'external'`.
                if healed {
                    ctx.make_stale(target, Some(actor));
                }
                healed
            }
            StatusMoveEffect::Volatile(_) => false,
            // Weather targets the field, never a Pokémon (dispatched in `execute`).
            StatusMoveEffect::Weather(_) => false,
            // Roar / Whirlwind: refused (Showdown `-fail`) when the target's side has no bench.
            StatusMoveEffect::ForceSwitch => ctx.request_drag_out(target, source),
            StatusMoveEffect::WeatherHeal(_) => {
                matches!(
                    ctx.apply_heal(crate::engine::HealRequest {
                        target,
                        amount: weather_heal,
                        source,
                        direct: false,
                    }),
                    crate::engine::HealResult::Applied { .. }
                )
            }
            StatusMoveEffect::Heal(_)
                if ctx.hp(target).is_some_and(|hp| {
                    crate::engine::heal_fails_255_short(&self.rules.conditions, hp, max_hp)
                }) =>
            {
                false
            }
            StatusMoveEffect::Heal(fraction) => {
                let numerator = u32::from(max_hp) * u32::from(fraction.numerator);
                let denominator = u32::from(fraction.denominator.max(1));
                let amount = if self.rules.conditions.heal_rounds_half_up {
                    (numerator + denominator / 2) / denominator
                } else {
                    numerator / denominator
                } as u16;
                matches!(
                    ctx.apply_heal(crate::engine::HealRequest {
                        target,
                        amount,
                        source,
                        direct: false,
                    }),
                    crate::engine::HealResult::Applied { .. }
                )
            }
        };
        if applied {
            (HitOutcome::Effect { target }, true, None)
        } else {
            // Showdown's line for it (R-M11-294): Gen 1-2's `moveHit` names the target, later
            // ones the user. A heal at full HP is the target's `-fail|target|heal` (Gen 1-2 a
            // bare `-fail|target`); stages that did not move are Gen 2+'s `-boost|p|stat|0`; a
            // status or volatile refused says why on its own line (`setStatus`'s `-fail|target|
            // st`, `-immune`, an ability's, Safeguard's — `null`), only a different status held
            // already failing the move; a volatile held already fails it.
            let early = self.rules.generation() <= crate::spec::Generation::Gen2;
            let named = if early { target } else { actor };
            let (reason, shown, named) = match effect {
                // Gen 2-4's Moonlight and its kin heal in their own `onHit`, which says nothing.
                StatusMoveEffect::WeatherHeal(_)
                    if self.rules.generation() <= crate::spec::Generation::Gen4 =>
                {
                    (MoveFailReason::NoEffect, false, named)
                }
                // Gen 4-5's Heal Pulse heals in its own `onHit`, whose `false` is a bare
                // `-fail|user` (the gen5 mod's; Gen 6+ write `-fail|target|heal`).
                StatusMoveEffect::TargetHeal(_)
                    if full_hp_before
                        && self.rules.generation() <= crate::spec::Generation::Gen5 =>
                {
                    (MoveFailReason::NoEffect, true, actor)
                }
                StatusMoveEffect::Heal(_)
                | StatusMoveEffect::WeatherHeal(_)
                | StatusMoveEffect::TargetHeal(_)
                    if full_hp_before && !early =>
                {
                    (MoveFailReason::FullHp, true, target)
                }
                StatusMoveEffect::Heal(_)
                | StatusMoveEffect::WeatherHeal(_)
                | StatusMoveEffect::TargetHeal(_) => (MoveFailReason::NoEffect, true, named),
                StatusMoveEffect::StatStages(_) => (
                    MoveFailReason::NoEffect,
                    self.rules.generation() == crate::spec::Generation::Gen1,
                    target,
                ),
                // A different status held: `setStatus`'s `-fail|user` from Gen 2 (Gen 1's
                // `moveHit` names the target).
                StatusMoveEffect::SetStatus(status) => (
                    MoveFailReason::NoEffect,
                    status_before.is_some_and(|held| held != *status),
                    if self.rules.generation() == crate::spec::Generation::Gen1 {
                        target
                    } else {
                        actor
                    },
                ),
                // Heal Block on a target under one: `-fail|target|move: Heal Block`.
                StatusMoveEffect::Volatile(VolatileConditionKind::HealBlock) => {
                    (MoveFailReason::NoEffect, !refused_quietly, target)
                }
                // Psycho Shift: no status to pass on fails it (`onTryHit`'s `false`); one passed
                // on is the move's own status (a different one held, `-fail`; else the target's
                // line says why).
                StatusMoveEffect::TransferStatus => (
                    MoveFailReason::NoEffect,
                    match user_status_before {
                        None => true,
                        Some(passed) => status_before.is_some_and(|held| held != passed),
                    },
                    named,
                ),
                // Stages that did not move and a volatile that did not take either (Tar Shot at -6
                // on a target tarred already, Swagger at +6 on a confused one): the
                // `-boost|p|stat|0`'s `null` and the volatile's `false` make Showdown's
                // `didSomething` false, `-fail|user`. Defense Curl's and Minimize's restart is
                // `null`, as is a refusal that said why.
                StatusMoveEffect::StagesThen(
                    _,
                    FollowUp::Volatile(
                        VolatileConditionKind::TarShot | VolatileConditionKind::Confusion,
                    ),
                ) if !stages_moved
                    && !refused_quietly
                    && !follow_up_dropped
                    && self.rules.generation() != crate::spec::Generation::Gen1 =>
                {
                    (MoveFailReason::NoEffect, true, named)
                }
                // Stages that did not move, as a stat move's (Defense Curl at +6).
                StatusMoveEffect::StagesThen(..) if !stages_moved => (
                    MoveFailReason::NoEffect,
                    self.rules.generation() == crate::spec::Generation::Gen1,
                    target,
                ),
                // Toxic Thread: its status, as a status move's.
                StatusMoveEffect::StagesThen(_, FollowUp::Status(status)) => (
                    MoveFailReason::NoEffect,
                    status_before.is_some_and(|held| held != *status),
                    named,
                ),
                // Gen 1's `moveHit` says nothing of a volatile that did not take.
                StatusMoveEffect::Volatile(_) | StatusMoveEffect::StagesThen(..) => (
                    MoveFailReason::NoEffect,
                    !refused_quietly && self.rules.generation() != crate::spec::Generation::Gen1,
                    named,
                ),
                _ => (MoveFailReason::NoEffect, true, named),
            };
            (
                HitOutcome::NoEffect { target },
                restarted,
                Some(StatusFailLine {
                    reason,
                    shown,
                    named,
                    own: reason == MoveFailReason::FullHp
                        || named == target
                        || matches!(
                            effect,
                            StatusMoveEffect::SetStatus(_)
                                | StatusMoveEffect::StagesThen(_, FollowUp::Status(_))
                        ),
                }),
            )
        }
    }
}

/// A volatile a status move sets (`result`): an ability's refusal says so
/// (`BattleContext::announce_volatile_refusal`), and then the move does not. Yawn's Safeguard
/// and Electric Terrain said so already (`BattleContext::set_yawn`).
fn set_or_refused(
    ctx: &mut BattleContext<'_>,
    target: crate::ids::PokemonId,
    kind: VolatileConditionKind,
    result: Result<(), crate::engine::ConditionApplyError>,
    refused_quietly: &mut bool,
) -> bool {
    if result == Err(crate::engine::ConditionApplyError::Immune) {
        *refused_quietly |=
            ctx.announce_volatile_refusal(target, kind) || kind == VolatileConditionKind::Yawn;
    }
    result.is_ok()
}
