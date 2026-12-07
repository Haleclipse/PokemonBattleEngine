//! The reader's announcements: `-activate`, `-singleturn`, `-ability`, `-endability`, Powder, a
//! Substitute struck.

use serde_json::Value;

use crate::support::scenario::log::decisions::hands_over_an_ability;
use crate::support::scenario::log::reader::{DecisionReader, take_crit, who};
use crate::support::scenario::model::{ActionOracle, sleeps_through};
use crate::support::scenario::plan::announced_chance;
use crate::support::scenario::{current, who_from_text};

impl<'a> DecisionReader<'a> {
    /// A hit a Substitute took (`-activate|p|Substitute`, `-end|p|Substitute`).
    pub(super) fn on_substitute_struck(&mut self, event: &Value) {
        let Self {
            out, pending_crits, ..
        } = self;
        // A hit absorbed by (or breaking) a Substitute is a landed hit without an HP
        // commit; it still consumed a critical-hit roll.
        if let Some(action) = out.last_mut() {
            let holder = who_from_text(&event["args"][0]);
            action
                .crits
                .push(holder.as_ref().is_some_and(|h| take_crit(pending_crits, h)));
            action.substitute_hits.push(true);
            action.hit_targets.push(holder.clone());
            action.hit_hp.push(None);
            action.hit_hp_before.push(None);
            if let Some(holder) = holder {
                action
                    .substitute_struck
                    .push((holder, event["kind"] == "end"));
            }
        }
    }

    /// Powder blowing up the user's Fire move (`-activate|user|move: Powder`).
    pub(super) fn on_powder(&mut self, event: &Value) {
        let Self {
            out, powder_blowup, ..
        } = self;
        if let Some(user) = who_from_text(&event["args"][0])
            && let Some(action) = out.last_mut()
            && action.user == user
        {
            action.cant = Some("move: Powder".into());
            action.hit = false;
            *powder_blowup = Some(user);
        }
    }

    /// A `-singleturn`: Magic Coat up, Instruct's target, a protection.
    pub(super) fn on_singleturn(&mut self, event: &Value) {
        let Self {
            out,
            instructed_next,
            magic_coat_up,
            ..
        } = self;
        if event["move"] == "move: Magic Coat"
            && let Some(user) = who(&event["pokemon"])
        {
            magic_coat_up.push(user);
        }
        if event["move"] == "move: Instruct" {
            *instructed_next = who(&event["pokemon"]);
        } else if let (Some(action), Some(user)) = (out.last_mut(), who(&event["pokemon"])) {
            if action.user == user {
                action.protected = true;
            } else if action.snatched_by.as_ref() == Some(&user) {
                action.snatcher_protected = true;
            }
        }
    }

    /// Any other `-activate`.
    pub(super) fn on_activate(&mut self, position: usize, event: &Value) {
        let events = self.events;
        let reading = self.reading;
        let Self {
            out,
            announced_cure,
            synchronizing,
            instructed_next,
            instructed_chances,
            pursuit_intercept,
            ability_announced,
            ..
        } = self;
        let args = event["args"].as_array().cloned().unwrap_or_default();
        let what = args.get(1).and_then(Value::as_str).unwrap_or("");
        // A priority chance of the action Instruct is building for its target.
        if instructed_next.is_some()
            && args.first().and_then(who_from_text) == *instructed_next
            && let Some(chance) = announced_chance(what)
        {
            instructed_chances.push(chance);
        }
        if what == "ability: Forewarn"
            && let Some(action) = out.last_mut()
            && hands_over_an_ability(action)
        {
            action.forewarned.push(
                args.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
            );
        }
        if let Some(action) = out.last_mut()
            && args.first().and_then(who_from_text).as_ref() == Some(&action.user)
        {
            match what {
                "move: Magnitude" => {
                    action.magnitude = args
                        .get(2)
                        .and_then(Value::as_str)
                        .and_then(|n| n.parse().ok());
                }
                "move: Fickle Beam" => action.power_chance = true,
                _ => {}
            }
        }
        if what == "ability: Synchronize" {
            *synchronizing = args.first().and_then(who_from_text);
        }
        // Lightning Rod / Storm Drain drew the move whose `move` line came last
        // (`onAnyRedirectTarget` announces only a target it changed): the line names
        // the holder, and the move was aimed at another first (R-M11-7).
        if matches!(what, "ability: Lightning Rod" | "ability: Storm Drain")
            && let Some(action) = out.last_mut()
            && let Some(holder) = args.first().and_then(who_from_text)
        {
            match action.called.last_mut() {
                Some(called) => called.redirected_by = Some(holder),
                None => action.redirected_by = Some(holder),
            }
        }
        // A contact reaction taking the user's ability away for the rest of its move.
        if matches!(
            what,
            "ability: Mummy" | "ability: Lingering Aroma" | "ability: Wandering Spirit"
        ) && let Some(action) = out.last_mut()
            && args.get(2).and_then(who_from_text).as_ref() == Some(&action.user)
            && action.ability_taken_after.is_none()
        {
            action.ability_taken_after = Some(action.crits.len());
        }
        // Wandering Spirit trades through Showdown's `skillSwap`, which names the attacker
        // first: `-activate|user|Skill Swap|…|[of] holder` — not the Skill Swap move's
        // own trade (R-M8-133).
        if what == "Skill Swap"
            && let Some(action) = out.last_mut()
            && action.move_name.as_deref() != Some("Skill Swap")
            && args.first().and_then(who_from_text).as_ref() == Some(&action.user)
            && action.ability_taken_after.is_none()
        {
            action.ability_taken_after = Some(action.crits.len());
            action.ability_traded = true;
        }
        // A Dancer about to dance along: its dance (or the BeforeMove that stops it) is
        // an action of its own.
        if what == "ability: Dancer"
            && let Some(dancer) = args.first().and_then(who_from_text)
        {
            let mut dance = ActionOracle::new(dancer);
            dance.danced = true;
            out.push(dance);
        }
        if let Some(name) = what.strip_prefix("ability: ") {
            *ability_announced = reading
                .curing_abilities
                .contains(name)
                .then(|| args.first().and_then(who_from_text))
                .flatten();
        }
        if what == "move: Spite"
            && let Some(action) = out.last_mut()
            && action.used_move().is_some_and(|name| name == "Spite")
        {
            action.spite_drop = args
                .get(3)
                .and_then(Value::as_str)
                .and_then(|n| n.parse().ok());
        }
        if what == "item: Focus Band"
            && let (Some(action), Some(holder)) =
                (out.last_mut(), args.first().and_then(who_from_text))
        {
            let hits = action.crits.len();
            action.focus_band_held.push((holder, hits));
        }
        if what == "move: Endure"
            && let (Some(action), Some(holder)) =
                (out.last_mut(), args.first().and_then(who_from_text))
        {
            action.endure_held.push(holder);
        }
        if what == "move: Pursuit" {
            *pursuit_intercept = args.first().and_then(who_from_text);
        }
        // Snatch taking the move in progress: what its snatcher does with it is this
        // action's (R-M11-100).
        if what == "move: Snatch"
            && let (Some(action), Some(snatcher)) =
                (out.last_mut(), args.first().and_then(who_from_text))
        {
            action.snatched_by = Some(snatcher);
        }
        // Bide storing energy (`-activate|user|move: Bide`, Gen 1 `-activate|user|Bide`):
        // the holder's action, with no move line — but not a biding Dancer's as it starts
        // to dance: that is its Bide condition's `onBeforeMove` letting the dance go on
        // (R-M11-94); nor one whose own move line follows (an Encore's Metronome the
        // storing turn lets go on, R-M11-233).
        if matches!(what, "move: Bide" | "Bide")
            && args.len() == 2
            && let Some(user) = args.first().and_then(who_from_text)
            && !out.last().is_some_and(|action| {
                action.danced && action.user == user && action.move_name.is_none()
            })
            && !events.get(position + 1).is_some_and(|next| {
                next["kind"] == "move" && who(&next["user"]).as_ref() == Some(&user)
            })
        {
            current(out, user).move_name = Some("Bide".into());
        }
        if what == "confusion"
            && let Some(user) = args.first().and_then(who_from_text)
        {
            sleeps_through(out, &user);
            current(out, user);
        }
        // `-activate|target|move: Bind|[of] source`: the target got bound by this hit.
        // (`-activate|p|move: Attract|[of] …` is an infatuated Pokémon's BeforeMove.)
        if what.starts_with("move: ")
            && what != "move: Attract"
            && args
                .get(2)
                .and_then(Value::as_str)
                .is_some_and(|of| of.starts_with("[of]"))
            && let (Some(action), Some(target)) =
                (out.last_mut(), args.first().and_then(who_from_text))
        {
            if action.damages.iter().any(|(t, _)| *t == target) {
                action.secondary_applied = true;
                action.secondary_on.push((
                    target.clone(),
                    "start:partiallytrapped".to_string(),
                    action.crits.len(),
                ));
            }
            action
                .applied
                .push((target, "start:partiallytrapped".to_string()));
        }
        if matches!(
            what,
            "move: Heal Bell" | "move: Aromatherapy" | "ability: Shed Skin"
        ) {
            *announced_cure = args.first().and_then(who_from_text).map(|w| w.side);
        }
        // Protect / Detect / Telepathy stopped the move at TryHit on this target:
        // like an immunity, no accuracy, critical or damage decision is drawn for it.
        // (Gen 2-4 report the guard without the `move: ` prefix.)
        if matches!(
            what.strip_prefix("move: ").unwrap_or(what),
            "Protect"
                | "Detect"
                // Max Guard (DESIGN.md §44.5): Dynamax's protection, `-activate|p|move:
                // Max Guard`.
                | "Max Guard"
                | "Wide Guard"
                | "Quick Guard"
                | "Crafty Shield"
                | "Mat Block"
                | "Psychic Terrain"
                | "ability: Telepathy"
                | "item: Safety Goggles"
        ) && let (Some(action), Some(target)) =
            (out.last_mut(), args.first().and_then(who_from_text))
            // The move's user: a move sent back at the action's own user is its
            // reflector's, so the user's Safety Goggles stop it too (R-M11-195).
            && target != *action.called.last().map_or(&action.user, |c| &c.user)
        {
            action.guarded.push(target.clone());
            action.try_hit_blocked.push(target.clone());
            action.immune.push(target);
        }
    }

    /// Gastro Acid setting the target's ability aside (`-endability|p`): a sleep it is in
    /// counts down without its Early Bird from here on, as for an ability a move gave
    /// (R-M11-306).
    pub(super) fn on_endability(&mut self, event: &Value) {
        let out = &mut self.out;
        if let (Some(action), Some(who)) = (
            out.last_mut(),
            event["args"]
                .as_array()
                .and_then(|args| args.first())
                .and_then(who_from_text),
        ) {
            action.abilities_set.push((who, String::new()));
        }
    }

    /// Lightning Rod / Storm Drain / Motor Drive / Well-Baked Body / Sap Sipper / Wind Rider
    /// took the move instead of being hit (`-ability|target|Lightning Rod|boost`): like an
    /// immunity, the target draws no decision.
    pub(super) fn on_ability(&mut self, event: &Value) {
        let Self {
            out,
            in_residual,
            ability_stat_change,
            cotton_down,
            ..
        } = self;
        let args = event["args"].as_array().cloned().unwrap_or_default();
        let ability = args.get(1).and_then(Value::as_str).unwrap_or("");
        // `-ability|p|New|Old|[from] …` changes an ability (Role Play, Trace …): it is
        // no absorption, and no Mirror Armor sending a drop back.
        let changes_ability = args
            .iter()
            .any(|arg| arg.as_str().is_some_and(|arg| arg.starts_with("[from]")));
        // One a move gave (Entrainment): a sleep it is in counts down by it from here on
        // (R-M11-181).
        if args.iter().any(|arg| {
            arg.as_str()
                .is_some_and(|arg| arg.starts_with("[from] move: "))
        }) && let (Some(action), Some(who)) =
            (out.last_mut(), args.first().and_then(who_from_text))
        {
            action.abilities_set.push((who, ability.to_string()));
        }
        if !changes_ability
            && matches!(
                ability,
                "Lightning Rod"
                    | "Storm Drain"
                    | "Motor Drive"
                    | "Well-Baked Body"
                    | "Sap Sipper"
                    | "Wind Rider"
            )
            && let (Some(action), Some(target)) =
                (out.last_mut(), args.first().and_then(who_from_text))
            // The move's user: a move sent back at the action's own user (Magic Coat's,
            // Magic Bounce's) is its reflector's, so the user takes it in too — a Sap
            // Sipper's Grass Whistle a Magic Coat returned (R-M11-78), as the absorbing
            // heals below.
            && target != *action.called.last().map_or(&action.user, |c| &c.user)
            && action.move_name.is_some()
        {
            action.hit = false;
            action.absorbed.push(target.clone());
            action.try_hit_blocked.push(target.clone());
            action.immune.push(target);
        }
        if ability == "Cotton Down" {
            *cotton_down = true;
        }
        if ability == "Sturdy"
            && args.len() == 2
            && let (Some(action), Some(holder)) =
                (out.last_mut(), args.first().and_then(who_from_text))
        {
            action.sturdy_held.push(holder);
        }
        if args.get(2).and_then(Value::as_str) == Some("boost")
            && !matches!(
                ability,
                "Lightning Rod"
                    | "Storm Drain"
                    | "Motor Drive"
                    | "Well-Baked Body"
                    | "Sap Sipper"
                    | "Wind Rider"
            )
        {
            *ability_stat_change = args.first().and_then(who_from_text);
        }
        // Mirror Armor sent a stat drop back (`-ability|target|Mirror Armor`): on a
        // target the move damaged, that drop was the move's secondary landing, though
        // the protocol then shows it on the user or, when the user refuses it too, not
        // at all. One in the residual sends back a drop of the residual's own (Syrup
        // Bomb's Speed drop, Octolock's): no move's secondary (R-M11-75).
        if ability == "Mirror Armor"
            && !changes_ability
            && !*in_residual
            && let (Some(action), Some(target)) =
                (out.last_mut(), args.first().and_then(who_from_text))
            && target != action.user
            && action.damages.iter().any(|(t, _)| *t == target)
        {
            action.secondary_applied = true;
            let hits = action.crits.len();
            action
                .secondary_on
                .push((target, "reflected".to_string(), hits));
        }
    }
}
