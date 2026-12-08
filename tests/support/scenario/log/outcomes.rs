//! The reader's outcomes of a hit: a critical hit, a miss, an immunity, the damage, a failure, a
//! hit count, a clause or Sweet Veil stopping a status.

use pokemon_battle_engine::data;
use serde_json::Value;

use crate::support::scenario::log::reader::{DecisionReader, Recent, take_crit, who};
use crate::support::scenario::model::Who;
use crate::support::scenario::{current, who_from_text};

impl<'a> DecisionReader<'a> {
    /// A `-crit`, kept until its target's damage.
    pub(super) fn on_crit(&mut self, event: &Value) {
        let pending_crits = &mut self.pending_crits;
        if let Some(target) = who(&event["pokemon"]) {
            pending_crits.push(target);
        }
    }

    /// `-fail|target|heal`: a move's heal found its target at full HP (Present's heal;
    /// Gen 2's `moveHit` prints a bare `-fail|target`, below).
    pub(super) fn on_heal_failed(&mut self, event: &Value) {
        let out = &mut self.out;
        if let (Some(action), Some(target)) = (out.last_mut(), who(&event["pokemon"])) {
            action.applied.push((target, "fail:heal".to_string()));
        }
    }

    /// Any other `-fail`.
    pub(super) fn on_fail(&mut self, event: &Value, recent: Recent) {
        let Recent {
            after_synchronize, ..
        } = recent;
        let out = &mut self.out;
        // `-fail|user|tox`: a status bounced back on the user (Synchronize) found it
        // already statused — the user's move did not fail. Showdown `setStatus` prints
        // that when the status is the same; a different one it refuses with a bare
        // `-fail|user` (and `[still]` on the user's move line) right after the user's
        // own Synchronize announced itself. So is `-fail|user|slp|[from] Uproar`: the
        // sleep a reaction to its hit (Effect Spore) would have put on it, refused by an
        // uproar (§15.12).
        let status_refused = matches!(
            event["detail"]
                .as_str()
                .and_then(|detail| detail.split('|').next()),
            Some("psn" | "tox" | "brn" | "par" | "slp" | "frz")
        );
        // The sleep a reaction to its hit (Effect Spore) drew for the user, which an uproar
        // keeps off: drawn all the same, as one Sweet Veil stops (R-M11-293).
        if event["detail"]
            .as_str()
            .is_some_and(|detail| detail.starts_with("slp|[from] Uproar"))
            && let (Some(action), Some(target)) = (out.last_mut(), who(&event["pokemon"]))
            && target == action.user
            && action.move_name.is_some()
            && !action.crits.is_empty()
        {
            action.contact_sleep_blocked.push(action.crits.len());
        }
        // On a target the move hit: its secondary's sleep was drawn, and an uproar kept it off
        // (Relic Song's 10% during Lugia's Uproar), as Sweet Veil's block does (`on_block`).
        if event["detail"]
            .as_str()
            .is_some_and(|detail| detail.starts_with("slp|[from] Uproar"))
            && let (Some(action), Some(target)) = (out.last_mut(), who(&event["pokemon"]))
            && target != action.user
            && action.move_name.is_some()
            && action.damages.iter().any(|(hit, _)| *hit == target)
        {
            action.secondary_applied = true;
            let hits = action.crits.len();
            action
                .secondary_on
                .push((target, "status:slp".to_string(), hits));
        }
        // `-fail|user|unboost|[from] ability: Clear Body`: a stat drop on the user was
        // refused (the Intimidate of a Pokémon its Dragon Tail dragged in), not its move.
        let stat_change_refused = event["detail"]
            .as_str()
            .is_some_and(|detail| detail.starts_with("unboost") || detail.starts_with("boost"));
        // A bare `-fail|target` on someone else: the move's effect failed on that target
        // (Gen 2's `moveHit`: Present's heal at full HP).
        if let (Some(action), Some(target)) = (out.last_mut(), who(&event["pokemon"]))
            && action.user != target
            && action.move_name.is_some()
            && event["detail"].is_null()
        {
            action.applied.push((target, "fail".to_string()));
        }
        if let (Some(action), Some(user)) = (out.last_mut(), who(&event["pokemon"]))
            && action.user == user
            && action.move_name.is_some()
            && !status_refused
            && !stat_change_refused
            && after_synchronize.as_ref() != Some(&user)
        {
            action.failed = true;
            if event["detail"]
                .as_str()
                .is_some_and(|detail| detail.starts_with("move: "))
            {
                action.fail_named_the_move = true;
            }
        }
    }

    /// A format clause refusing the status the action rolled (Freeze Clause Mod, Sleep
    /// Clause Mod, M9.5): the roll landed, and the clause stopped it.
    pub(super) fn on_message(&mut self, event: &Value) {
        let out = &mut self.out;
        let status = match event["text"].as_str().unwrap_or("") {
            "Freeze Clause activated." => Some("frz"),
            "Sleep Clause Mod activated." => Some("slp"),
            _ => None,
        };
        if let (Some(status), Some(action)) = (status, out.last_mut())
            && let Some(target) = action
                .damages
                .last()
                .map(|(target, _)| target.clone())
                .or_else(|| action.move_target.clone())
        {
            action.secondary_applied = true;
            let hits = action.crits.len();
            action
                .secondary_on
                .push((target, format!("status:{status}"), hits));
        }
    }

    /// A `-hitcount`.
    pub(super) fn on_hitcount(&mut self, event: &Value) {
        let out = &mut self.out;
        if let Some(action) = out.last_mut() {
            action.hit_count = event["count"].as_u64().map(|n| n as u16);
        }
    }

    /// A `-miss`.
    pub(super) fn on_miss(&mut self, event: &Value) {
        let out = &mut self.out;
        if let Some(action) = out.last_mut() {
            action.hit = false;
            if let Some(target) = who_from_text(&event["detail"]) {
                // A move another Pokémon sent back (Magic Bounce) reports its checks
                // first; a miss of the user's own move after it is the action's, not the
                // reflected move's (`-miss|user|target` names whose it is, R-M11-292).
                let same = |a: &Who, b: &Who| a.side == b.side && a.name == b.name;
                let by = who(&event["pokemon"]);
                let own_after_reflection = by.as_ref().is_some_and(|by| same(by, &action.user))
                    && action
                        .called
                        .last()
                        .is_some_and(|called| !same(&called.user, &action.user));
                if own_after_reflection {
                    let at = action.called[0].outcomes_from.0;
                    action.missed.insert(at, target);
                    for called in &mut action.called {
                        called.outcomes_from.0 += 1;
                    }
                } else {
                    action.missed.push(target);
                }
            }
        }
    }

    /// An `-immune`.
    pub(super) fn on_immune(&mut self, event: &Value) {
        let Self { out, dragging, .. } = self;
        if let Some(action) = out.last_mut() {
            let immune = who(&event["pokemon"]);
            // The user shrugging off a reaction to its own move (Synchronize passing a
            // paralysis back to an Electric type) is not the move being blocked.
            let reaction_on_user = immune
                .as_ref()
                .is_some_and(|who| *who == action.user && action.move_target.as_ref() != Some(who));
            // Nor is one on a target the move already hit (Synchronize passing the
            // attacker's Static paralysis on to an Electric target).
            let already_hit = immune
                .as_ref()
                .is_some_and(|who| action.damages.iter().any(|(hit, _)| hit == who));
            // Own Tempo's `onHit` (`-immune|p|confusion|[from] ability: Own Tempo`, the
            // one `-immune` naming an effect) speaks once the move landed: Swagger's
            // boost stands, and its accuracy was drawn (DESIGN.md R-M9-29). So did a
            // move that dragged a Pokémon in: an `-immune` after the drag is the
            // entrant's entry (its Intimidate meeting a Substitute), the move's last
            // effect long done (R-M10-9).
            let landed = *dragging
                || event["detail"]
                    .as_str()
                    .is_some_and(|detail| detail.starts_with("confusion|"));
            if !reaction_on_user && !already_hit && !landed {
                action.hit = false;
                if let Some(target) = immune {
                    // An absorbing ability's refusal (`[from] ability: Volt Absorb` at
                    // full HP) is its TryHit; Levitate's is the natural immunity.
                    if event["detail"]
                        .as_str()
                        .is_some_and(|d| d.contains("[from] ability:") && !d.contains("Levitate"))
                    {
                        action.try_hit_blocked.push(target.clone());
                    }
                    action.immune.push(target);
                }
            }
        }
    }

    /// The damage of Powder's blow-up on the user.
    pub(super) fn on_powder_damage(&mut self, event: &Value) {
        let Self {
            out, powder_blowup, ..
        } = self;
        let hp = event["hp"].as_u64().unwrap_or(0) as u16;
        if let (Some(action), Some(target)) = (out.last_mut(), powder_blowup.take()) {
            action.damages.push((target, hp));
        }
    }

    /// Any other `-damage`.
    pub(super) fn on_damage(&mut self, event: &Value) {
        let reading = self.reading;
        let status_after_action = self.reading.status_after_action;
        let Self {
            out,
            pending_crits,
            dragging,
            pursuit_held_switch,
            pursued_entrant,
            instructed_next,
            entrant,
            pursuit_intercept,
            ..
        } = self;
        let hp = event["hp"].as_u64().unwrap_or(0) as u16;
        let from = event["from"].as_str();
        // Gen 1-2: a Pokémon whose turn shows nothing (Gen 1: held by a trapping move that
        // goes on) still takes its after-own-action residual (Leech Seed, poison, burn) as
        // its turn ends: that is its own silent action, not the one before (R-M8-93);
        // first in the turn too, ahead of a tied foe's move (R-M8-108) — not right after
        // an entry (a Baton Pass's: the passer's own residual on its replacement).
        // Gen 2's own switch-in residual (`onAfterSwitchInSelf` of poison and burn) on the
        // Pokémon a Pursuit held back as it came in: the pursuer's action, as its
        // hazards are (R-M8-168).
        let switch_in_residual =
            status_after_action && from.is_some_and(|f| f == "[from] psn" || f == "[from] brn");
        if status_after_action
            && let Some(target) = who(&event["pokemon"])
            && pursued_entrant.as_ref() != Some(&target)
            && out
                .last()
                .map_or(entrant.is_none(), |action| action.user != target)
            && !out.iter().any(|action| action.user == target)
            && from
                .is_some_and(|f| f == "[from] psn" || f == "[from] brn" || f.contains("Leech Seed"))
        {
            current(out, target.clone()).damages.push((target, hp));
            return;
        }
        if let (Some(action), Some(target)) = (out.last_mut(), who(&event["pokemon"])) {
            let hazard =
                from.is_some_and(|f| ["Stealth Rock", "Spikes"].iter().any(|h| f.contains(h)));
            let pursued = pursued_entrant.as_ref() == Some(&target);
            if ((*dragging || pursued) && hazard) || (pursued && switch_in_residual) {
                action.damages.push((target, hp));
            } else if from.is_some_and(|f| f.contains("confusion")) {
                action.damages.push((target, hp));
                action.cant = Some("confusion".into());
                action.hit = false;
                // A confusion self-hit ends the action with no `cant` line: an action
                // Instruct injected ends here, not at the Pokémon's own move after it
                // (R-M11-130).
                if instructed_next.as_ref() == Some(&action.user) {
                    *instructed_next = None;
                    action.instructed = true;
                }
                // An intercepting Pursuit whose user hurt itself instead: the switch it
                // held up still goes on inside this step, as after a `cant` (R-M11-118).
                if let Some(pursued) = pursuit_intercept.take() {
                    *pursuit_held_switch = Some(pursued);
                }
            } else if target == action.user
                && action
                    .used_move()
                    .is_some_and(|name| reading.crashing_moves.contains(name))
                && from.is_none_or(|f| {
                    reading
                        .crashing_moves
                        .iter()
                        .any(|name| f == format!("[from] {}", data::to_id(name)))
                })
            {
                // The move's crash (Axe Kick's is `[from] highjumpkick`).
                action.damages.push((target, hp));
                action.crashed = true;
            } else if from.is_none()
                && action
                    .called
                    .last()
                    .is_some_and(|called| called.user == target && called.user != action.user)
            {
                // What a move another Pokémon took over costs its new user (a snatched
                // Belly Drum or Substitute: `directDamage`, no `[from]`): its own HP cost,
                // as the actor's own would be — no hit (R-M8-79).
            } else if from.is_some_and(|f| f.starts_with("[from] pokemon: ")) {
                // A busted Disguise's price (`this.damage`, `[from] pokemon:
                // Mimikyu-Busted`) right after the hit that broke it: an HP commit of
                // the action, no hit (DESIGN.md R-M8-91).
                action.damages.push((target, hp));
            } else if from.is_none() && target != action.user {
                let before = action
                    .damages
                    .iter()
                    .rev()
                    .find(|(who, _)| *who == target)
                    .map(|(_, hp)| *hp);
                action.damages.push((target.clone(), hp));
                action.crits.push(take_crit(pending_crits, &target));
                action.substitute_hits.push(false);
                action.hit_targets.push(Some(target.clone()));
                action.hit_hp.push(Some(hp));
                action.hit_hp_before.push(before);
            } else if target != action.user
                && action.used_move().is_some_and(|name| {
                    from == Some(format!("[from] {}", data::to_id(name)).as_str())
                })
            {
                // The move's own damage on someone it did not hit (Flame Burst's
                // splash on the target's partner: `[from] flameburst|[of] user`).
                action.damages.push((target, hp));
            } else if target == action.user
                // (Struggle's recoil is `[from] recoil`, lowercase.)
                && (from.is_some_and(|f| f.eq_ignore_ascii_case("[from] recoil"))
                    || from.is_some_and(|f| f.contains("item: Life Orb"))
                    // The move's own after-move self damage (Mind Blown, Steel Beam:
                    // `[from] mindblown`), a called one's too.
                    || action.used_move().is_some_and(|name| {
                        from == Some(
                            format!("[from] {}", data::to_id(name))
                                .as_str(),
                        )
                    })
                    // Gen 2: poison / burn, Leech Seed, Nightmare and Curse right after
                    // the user's own action (`onAfterMoveSelf`).
                    || (status_after_action
                        && from.is_some_and(|f| {
                            f == "[from] psn"
                                || f == "[from] brn"
                                || f.contains("Leech Seed")
                                || f == "[from] Nightmare"
                                || f == "[from] Curse"
                        }))
                    || (event["of"].as_str().is_some()
                        && from.is_some_and(|f| {
                            f.contains("ability:")
                                || f.contains("item:")
                                // A protection's contact punishment.
                                || f == "[from] Spiky Shield"
                        })))
            {
                // Recoil, Life Orb, the move's own self damage, or a reaction the target
                // dealt back (`[from]
                // ability: Rough Skin|[of] …`): the action's own HP commits on its
                // user. Residual drains come after the `residual` marker and are
                // skipped above.
                // A knock-out the move dealt its user after the hits (R-M11-185).
                if hp == 0
                    && (from.is_some_and(|f| {
                        f.eq_ignore_ascii_case("[from] recoil") || f.contains("item: Life Orb")
                    }) || action.used_move().is_some_and(|name| {
                        from == Some(format!("[from] {}", data::to_id(name)).as_str())
                    }))
                {
                    action.fell_after_move = true;
                }
                action.damages.push((target, hp));
            }
        }
    }

    /// Sweet Veil stopping a sleep (`-block|p|ability: Sweet Veil`).
    pub(super) fn on_block(&mut self, event: &Value) {
        let out = &mut self.out;
        if let (Some(action), Some(target)) = (out.last_mut(), who(&event["pokemon"]))
            && target == action.user
            && action.move_name.is_some()
            && !action.crits.is_empty()
        {
            action.contact_sleep_blocked.push(action.crits.len());
        }
        // On a target the move hit: its secondary's sleep was drawn, and stopped (Relic
        // Song's 10% on a Sweet Veil holder's partner, R-M11-43).
        if let (Some(action), Some(target)) = (out.last_mut(), who(&event["pokemon"]))
            && target != action.user
            && action.move_name.is_some()
            && action.damages.iter().any(|(hit, _)| *hit == target)
        {
            action.secondary_applied = true;
            let hits = action.crits.len();
            action
                .secondary_on
                .push((target, "status:slp".to_string(), hits));
        }
    }
}
