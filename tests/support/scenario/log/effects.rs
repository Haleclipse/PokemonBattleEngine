//! The reader's effects of an action: a status, a stage change, a heal, a condition started.

use serde_json::Value;

use crate::support::scenario::log::reader::{DecisionReader, Recent, text, who};
use crate::support::scenario::who_from_text;

impl<'a> DecisionReader<'a> {
    /// A stage change an ability just announced.
    pub(super) fn on_ability_boost(&mut self, recent: Recent) {
        let Recent {
            ability_boosting, ..
        } = recent;
        let ability_stat_change = &mut self.ability_stat_change;
        *ability_stat_change = ability_boosting;
    }

    /// A `-status`, a stage change or a `-heal`.
    pub(super) fn on_status_stage_or_heal(&mut self, event: &Value, recent: Recent) {
        let status_after_action = self.reading.status_after_action;
        let Recent { item_boosting, .. } = recent;
        let Self {
            out,
            dragging,
            item_stat_change,
            ..
        } = self;
        let kind = event["kind"].as_str().unwrap_or("");
        if let (Some(action), Some(target)) = (out.last_mut(), who(&event["pokemon"])) {
            // The target's ability statused the actor on contact (Static …). Gen 3-4
            // print Effect Spore's sleep bare (their `slp` names no ability): a sleep on
            // the actor after one of its own hits is that.
            let bare_sleep_after_a_hit = event["from"].is_null()
                && event["status"].as_str() == Some("slp")
                && action.move_name.is_some()
                && !action.crits.is_empty();
            if kind == "status"
                && target == action.user
                && (event["from"]
                    .as_str()
                    .is_some_and(|f| f.contains("ability:"))
                    || bare_sleep_after_a_hit)
            {
                action.contact_status = Some(text(&event["status"]));
                action.contact_status_after_hits = action.crits.len();
                action.contact_status_hits.push(action.crits.len());
                action.contact_status_of = event["of"].as_str().and_then(|of| {
                    who_from_text(&Value::String(of.trim_start_matches("[of] ").into()))
                });
            }
            // Drain and self-heal moves commit HP the engine traces as HealApplied, and so
            // does an absorbing ability on a target (Water Absorb, Volt Absorb), which
            // also stops the move there like an immunity. Residual heals come after the
            // `residual` marker and are skipped above.
            if kind == "heal" {
                let from = event["from"].as_str();
                let absorbed = from.is_some_and(|f| {
                    f.contains("ability: Water Absorb")
                        || f.contains("ability: Volt Absorb")
                        || f.contains("ability: Dry Skin")
                        || f.contains("ability: Earth Eater")
                });
                // Gen 2's Leech Seed heals the seeder silently within the action.
                let seeded = status_after_action && from == Some("[silent]");
                // A berry (or Berry Juice) an `Update` inside the action fed its holder
                // (a recording without the residual marker shows Leftovers here too);
                // Shell Bell's heal after the user's move (DESIGN.md R232).
                let item = from.is_some_and(|f| {
                    f.strip_prefix("[from] item: ").is_some_and(|item| {
                        item.ends_with(" Berry") || item == "Berry Juice" || item == "Shell Bell"
                    })
                });
                // Rest heals its user silently (DESIGN.md R170) — a called one too
                // (R-M8-70), a snatched one its snatcher.
                let rested = from == Some("[silent]")
                    && (target == action.user
                        || action
                            .called
                            .last()
                            .is_some_and(|called| called.user == target))
                    && action.used_move().is_some_and(|name| name == "Rest");
                // Cheek Pouch after a berry the action's `Update` fed its holder.
                let pouch = from == Some("[from] ability: Cheek Pouch");
                // Hospitality a Transform (or another ability change) started within
                // the action heals the partner (R-M8-84).
                let hospitality = from == Some("[from] ability: Hospitality");
                // A wish waiting on a slot an Ally Switch moved a Pokémon into (Gen 8+
                // `onSwap`, R-M8-86).
                let wished = matches!(
                    from,
                    Some("[from] move: Lunar Dance" | "[from] move: Healing Wish")
                );
                // A Z status move's own heal (Z-Refresh's `zMove.effect: 'heal'`) as the
                // move begins (DESIGN.md R-M9-22).
                let z_effect = from == Some("[zeffect]");
                if from.is_none()
                    || from.is_some_and(|f| f.contains("drain"))
                    || absorbed
                    || seeded
                    || item
                    || rested
                    || pouch
                    || hospitality
                    || wished
                    || z_effect
                {
                    let hp = event["hp"].as_u64().unwrap_or(0) as u16;
                    action.damages.push((target.clone(), hp));
                }
                // Stopped there, by the move it absorbed: one sent back at the action's
                // own user (Magic Bounce) is its reflector's, so the user absorbs it too.
                let mover = action.called.last().map_or(&action.user, |c| &c.user);
                if absorbed && target != *mover {
                    action.absorbed.push(target.clone());
                    action.try_hit_blocked.push(target.clone());
                    action.immune.push(target.clone());
                }
            }
            // A stat change names its stat: Flash Cannon's Special Defense drop is not the
            // Attack boost a Contrary target takes from an Intimidate in the same action.
            let label = match kind {
                "status" => format!("status:{}", text(&event["status"])),
                "boost" | "unboost" => format!("{kind}:{}", text(&event["stat"])),
                // A heal from something else within the action (Gen 2's Leech Seed after
                // the user's move heals the seeder `[silent]`) is not the move's own.
                "heal" if !event["from"].is_null() => "heal:from".to_string(),
                other => other.to_string(),
            };
            // Poison Touch / Toxic Chain on a target: the user's reaction to the hit, not
            // the move's own (a Poison Tail's poison, R-M10-41).
            let dealt = kind == "status"
                && target != action.user
                && event["from"].as_str().is_some_and(|f| {
                    f.contains("ability: Poison Touch") || f.contains("ability: Toxic Chain")
                });
            if dealt {
                action
                    .dealt_status
                    .push((target.clone(), action.crits.len()));
            }
            // No status an ability gave is the move's roll: a Synchronize sending the
            // user's status back at the target the move hit (a Gen 3 Kadabra paralysed
            // by Static after Thunder Punch, R-M10-60) among them.
            let by_ability = kind == "status"
                && event["from"]
                    .as_str()
                    .is_some_and(|f| f.contains("ability: "));
            let item_stat =
                matches!(kind, "boost" | "unboost") && item_boosting.as_ref() == Some(&target);
            if item_stat {
                *item_stat_change = item_boosting.clone();
            }
            // A drag ends the move's effects (Red Card's after them all, Dragon Tail's and
            // Roar's after the hit): a stat change after it is the entrant's entry — its
            // Intimidate — not the move's secondary nor its own on the user (R-M11-42).
            let entry = *dragging && matches!(kind, "boost" | "unboost");
            if action.damages.iter().any(|(t, _)| *t == target)
                && kind != "heal"
                && !item_stat
                && !by_ability
                && !entry
            {
                action.secondary_applied = true;
                let hits = action.crits.len();
                action
                    .secondary_on
                    .push((target.clone(), label.clone(), hits));
            }
            // Nor is an item's on the user (Mirror Herb copying the Maranga Berry its
            // hit fed the target): no Ancient Power boost of its own (R-M11-200).
            let users_item = item_stat && target == action.user;
            if target == action.user && !entry && !users_item {
                let hits = action.crits.len();
                action.user_applied_hits.push((label.clone(), hits));
            }
            if !users_item {
                action.applied.push((target, label));
            }
        }
    }

    /// A `-start`.
    pub(super) fn on_start(&mut self, event: &Value) {
        let out = &mut self.out;
        let args = event["args"].as_array().cloned().unwrap_or_default();
        // Flash Fire took the move (`-start|target|ability: Flash Fire`): like an
        // absorbing ability's `-ability … boost`, the target draws no decision
        // (DESIGN.md R172). The user's own Flash Fire too when the move in progress is
        // aimed at it — Magic Bounce or Magic Coat sent its Will-O-Wisp back (R-M9-54).
        if args.get(1).and_then(Value::as_str) == Some("ability: Flash Fire")
            && let (Some(action), Some(target)) =
                (out.last_mut(), args.first().and_then(who_from_text))
            && (target != action.user || action.move_target.as_ref() == Some(&target))
            && action.move_name.is_some()
        {
            action.hit = false;
            action.absorbed.push(target.clone());
            action.try_hit_blocked.push(target.clone());
            action.immune.push(target);
        }
        if let (Some(action), Some(target)) = (out.last_mut(), args.first().and_then(who_from_text))
        {
            let what = args.get(1).and_then(Value::as_str).unwrap_or("");
            // Gen 1 Mimic learnt a move (`-start|p|Mimic|Metronome`): which of the
            // target's slots it drew, read off the move it learned.
            if what == "Mimic" {
                action.mimicked = args.get(2).and_then(Value::as_str).map(str::to_owned);
                return;
            }
            // Uproar starting on its user: the move's own lock, no secondary.
            if what == "Uproar" && target == action.user {
                return;
            }
            // A lock's fatigue (Thrash and its kind): the holder's own confusion, no
            // effect of the move's. Two locks may end on the same turn, so the line's
            // Pokémon is matched to *its* action, not the last one (DESIGN.md R-M8-44).
            if what == "confusion"
                && args
                    .iter()
                    .any(|arg| matches!(arg.as_str(), Some("[fatigue]" | "[silent]")))
            {
                let owner = out
                    .iter()
                    .rposition(|action| action.user == target)
                    .unwrap_or(out.len().saturating_sub(1));
                out[owner].fatigue = true;
                return;
            }
            // Cursed Body on the user: the target's reaction to the hit.
            if what == "Disable"
                && target == action.user
                && args
                    .iter()
                    .any(|arg| arg.as_str() == Some("[from] ability: Cursed Body"))
            {
                let of = args.iter().find_map(|arg| {
                    arg.as_str()?
                        .strip_prefix("[of] ")
                        .map(|of| who_from_text(&Value::String(of.to_string())))
                });
                action.cursed_body.push((action.crits.len(), of.flatten()));
            }
            // Cute Charm on the user: the target's reaction to the hit.
            if what == "Attract"
                && target == action.user
                && args
                    .iter()
                    .any(|arg| arg.as_str() == Some("[from] ability: Cute Charm"))
            {
                let of = args.iter().find_map(|arg| {
                    arg.as_str()?
                        .strip_prefix("[of] ")
                        .map(|of| who_from_text(&Value::String(of.to_string())))
                });
                action.cute_charm = Some((action.crits.len(), of.flatten()));
                action.cute_charm_hits.push(action.crits.len());
            }
            // (Or past a doll the hit left standing: Gen 1's confusion, R-M8-93.)
            if action.damages.iter().any(|(t, _)| *t == target)
                || action
                    .substitute_struck
                    .iter()
                    .any(|(struck, broken)| *struck == target && !broken)
            {
                action.secondary_applied = true;
                action.secondary_on.push((
                    target.clone(),
                    format!("start:{what}"),
                    action.crits.len(),
                ));
            }
            if what == "Disable" {
                action.disabled_move = args.get(2).and_then(Value::as_str).map(str::to_owned);
            }
            if what == "typechange"
                && !args.iter().any(|arg| {
                    arg.as_str()
                        .is_some_and(|a| a == "[silent]" || a.starts_with("[from] ability:"))
                })
                && let Some(type_name) = args.get(2).and_then(Value::as_str)
            {
                action
                    .typechanges
                    .push((target.clone(), type_name.to_owned()));
            }
            if target == action.user {
                let hits = action.crits.len();
                action
                    .user_applied_hits
                    .push((format!("start:{what}"), hits));
            }
            action.applied.push((target, format!("start:{what}")));
        }
    }
}
