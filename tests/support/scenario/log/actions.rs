//! The reader's actions: a `move` line, a `cant`, Bide's release, a Pledge waiting, the notes that
//! end an action (a hint, no target, a disabled slot), a drag.

use serde_json::Value;

use crate::support::scenario::log::reader::{DecisionReader, text, who};
use crate::support::scenario::model::{
    CalledMove, TRY_MOVE_STOPPERS, UNNAMED_SOUND_MOVE, acts_on_its_own, sleeps_through,
};
use crate::support::scenario::{current, who_from_text};

impl<'a> DecisionReader<'a> {
    /// A `move` line: the action it starts, or a move its action called.
    pub(super) fn on_move(&mut self, event: &Value) {
        let Self {
            out,
            pending_crits,
            announced_cure,
            dragging,
            pursuit_held_switch,
            instructed_next,
            instructed_chances,
            pursuit_intercept,
            flung_berry,
            ..
        } = self;
        *announced_cure = None;
        *dragging = false;
        pending_crits.clear();
        // A called move (`[from] move: Metronome`, `[from] Magic Coat`, `[from] ability:
        // Magic Bounce`): Showdown prints it inside the calling action, and the user may
        // be another Pokémon than the actor's (a reflection, §42.8); the replay reads it
        // off that action.
        // A `[from]` marker the Shell runs inside the same action (Metronome and its
        // kind, `useMove`) attaches to the calling action; one that is its own action
        // (a combined Pledge's promotion, Dancer's `runMove`) starts a new one.
        // A locked move going on is the Pokémon's own action, not a move another one
        // called: Gen 1's `runMove` gives the move itself as its source (`|move|p|Skull
        // Bash|…|[from] Skull Bash`; no caller calls itself), Gen 2+ the lock
        // (`[from] lockedmove`: a two-turn move's attack, Outrage's later turns —
        // R-M8-63).
        let continues_itself = event["from"].as_str().is_some_and(|from| {
            from == format!("[from] {}", text(&event["move"])) || from == "[from] lockedmove"
        });
        // Shell Side Arm's category as the move starts (`[anim] Shell Side Arm
        // Physical`, its `onPrepareHit`): there even when a protection stops the move
        // before its `-hint` (R-M8-166; older recordings carry no `anim`).
        let shell_side_arm = event["anim"]
            .as_str()
            .and_then(|anim| anim.strip_prefix("Shell Side Arm "))
            .map(|category| category == "Physical");
        if event["from"]
            .as_str()
            .is_some_and(|from| from.starts_with("[from]") && !acts_on_its_own(from))
            && !continues_itself
            && let Some(user) = who(&event["user"])
            && let Some(action) = out.last_mut()
            && action.move_name.is_some()
        {
            let called = CalledMove::new(
                user,
                text(&event["move"]),
                who(&event["target"]),
                event["from"].as_str().map(str::to_string),
                action,
            );
            action.called.push(called);
            action.move_target = who(&event["target"]);
            if shell_side_arm.is_some() {
                action.physical_hint = shell_side_arm;
            }
            // A called move whose target is named without a position (Metronome's Poison
            // Gas at a foe Healing Wish took down, `p2: Mareep|[notarget]`) draws
            // nothing either (R-M8-86).
            if action
                .move_target
                .as_ref()
                .is_some_and(|t| t.slot.is_none())
            {
                action.failed = true;
                action.no_target = true;
                action.hit = false;
            }
            return;
        }
        if let Some(user) = who(&event["user"]) {
            sleeps_through(out, &user);
            let instructed = instructed_next.take().as_ref() == Some(&user);
            let chances = std::mem::take(instructed_chances);
            let action = current(out, user);
            action.instructed |= instructed;
            if instructed {
                action.instructed_chances = chances;
            }
            // A Z status move is logged as `Z-<move>` with the move as its `[anim]`
            // (Showdown `useMoveInner`): it is that move, Z-powered — Z-Rest heals as Rest
            // does (DESIGN.md R-M9-30).
            let logged = text(&event["move"]);
            let z_anim = event["anim"]
                .as_str()
                .filter(|anim| logged.strip_prefix("Z-") == Some(*anim));
            action.z_status = z_anim.is_some();
            action.move_name = Some(z_anim.map_or(logged.clone(), str::to_owned));
            action.intercepted =
                pursuit_intercept.take().is_some() && text(&event["move"]) == "Pursuit";
            *pursuit_held_switch = action.intercepted.then(|| who(&event["target"])).flatten();
            action.move_target = who(&event["target"]);
            action.own_target = who(&event["target"]);
            if logged == "Fling" {
                action.flung_berry = flung_berry.clone();
            }
            if shell_side_arm.is_some() {
                action.physical_hint = shell_side_arm;
            }
            // A target named without a position (`p1: Maushold|[notarget]`): the one
            // it was aimed at is gone and nobody took its place; the move draws nothing.
            // A foreseen attack goes on at the fallen foe (`getMoveTargets` keeps it for
            // a `futuremove`, R277): Gen 4 draws its damage then (R-M8-89).
            if action
                .move_target
                .as_ref()
                .is_some_and(|t| t.slot.is_none())
                && !matches!(
                    action.move_name.as_deref(),
                    Some("Future Sight" | "Doom Desire")
                )
            {
                action.failed = true;
                action.no_target = true;
                action.hit = false;
            }
        }
    }

    /// A `cant` line: an action that does not go ahead, and whose it is.
    pub(super) fn on_cant(&mut self, event: &Value) {
        let Self {
            out,
            pursuit_held_switch,
            instructed_next,
            magic_coat_up,
            pursuit_intercept,
            ..
        } = self;
        let detail = text(&event["detail"]);
        // Damp stopping the move in progress (`cant|holder|ability: Damp|move|[of] user`):
        // the user's action, not the holder's, is the one that does not go ahead.
        // Dazzling, Queenly Majesty, Armor Tail stop a foe's priority move the same way.
        let stopper = TRY_MOVE_STOPPERS
            .into_iter()
            .find(|ability| detail.starts_with(ability));
        if let Some(stopper) = stopper
            && let Some(action) = out.last_mut()
            && action.move_name.is_some()
        {
            action.cant = Some(stopper.to_string());
            action.cant_holder = who(&event["pokemon"]);
            action.hit = false;
        } else if let Some(user) = who(&event["pokemon"])
            && let Some(action) = out.last_mut()
            && action.user == user
            && action.move_name.as_deref() == detail.split('|').next()
        {
            // The move stopping itself once it started (Gen 3-4 Focus Punch's `onTry`,
            // Shell Trap's `onTryMove`: `move|user|Shell Trap` then `cant|user|Shell
            // Trap|Shell Trap`): that very action does not go ahead.
            action.cant = detail.split('|').next().map(str::to_string);
            action.hit = false;
        } else if let Some(user) = who(&event["pokemon"]) {
            let reason = detail.split('|').next().unwrap_or("").to_string();
            if reason != "slp" {
                sleeps_through(out, &user);
            }
            // Pollen Puff stopped by Heal Block after it was announced (its user's, at
            // TryMove, or its ally target's, as the heal fails): the move's own failure.
            if reason == "move: Heal Block"
                && let Some(last) = out.last_mut()
                && last.user == user
                && last.move_name.as_deref() == detail.split('|').nth(1)
            {
                last.failed = true;
                return;
            }
            // A move a caller called, refused as it is modified (Heal Block, Gravity:
            // `onModifyMove`, before its own `move` line): the caller's action goes on
            // to its end, the move it called having failed (R-M8-70).
            // Gen 3 Sleep Talk drawing a move with no PP left (`cant|user|nopp|sketch`,
            // issues.md I116): the move it called, which does not go ahead (R-M8-72).
            // Another move's (an instructed one right before) is not: the `cant` is
            // the user's own action (R-M8-84).
            if reason == "nopp"
                && let Some(last) = out.last_mut()
                && last.user == user
                && last.move_name.as_deref() == Some("Sleep Talk")
                && last.called.is_empty()
                && let Some(called) = detail.split('|').nth(1)
            {
                let called = CalledMove::new(user, called.to_string(), None, None, last);
                last.called.push(called);
                last.cant = Some(reason);
                last.hit = false;
                return;
            }
            // Throat Chop's refusal names no move (`cant|user|move: Throat Chop`): after
            // the user's caller, the move it called was a sound move (R-M8-148).
            if reason == "move: Throat Chop"
                && detail.split('|').nth(1).is_none()
                && let Some(last) = out.last_mut()
                && last.user == user
                && last.move_name.is_some()
                && last.called.is_empty()
            {
                let called =
                    CalledMove::new(user, UNNAMED_SOUND_MOVE.to_string(), None, None, last);
                last.called.push(called);
                last.failed = true;
                last.hit = false;
                return;
            }
            // A move Magic Coat sent back, refused its reflector as it is modified
            // (`cant|reflector|move: Throat Chop`, a sound move): the action's
            // reflection, which fails (R-M11-110). The coat's user has no action of its
            // own left this turn; a Pokémon whose own move Throat Chop stops prints the
            // same line after the move that chopped it.
            if reason == "move: Throat Chop"
                && detail.split('|').nth(1).is_none()
                && magic_coat_up.contains(&user)
                && let Some(last) = out.last_mut()
                && last.user != user
                && last.move_target.as_ref() == Some(&user)
                && let Some(reflected) = last.move_name.clone()
            {
                let from = Some("[from] Magic Coat".to_string());
                let called = CalledMove::new(user, reflected, None, from, last);
                last.called.push(called);
                last.failed = true;
                last.hit = false;
                return;
            }
            // The same for the move Snatch took from the action's user, refused its
            // snatcher (R-M11-100).
            if matches!(reason.as_str(), "move: Heal Block" | "move: Gravity")
                && let Some(last) = out.last_mut()
                && (last.user == user || last.snatched_by.as_ref() == Some(&user))
                && last.move_name.is_some()
                && let Some(called) = detail.split('|').nth(1)
            {
                let from = (last.user != user).then(|| "[from] Snatch".to_string());
                let called = CalledMove::new(user, called.to_string(), None, from, last);
                last.called.push(called);
                last.failed = true;
                last.hit = false;
                return;
            }
            // An action Instruct injected that does not go ahead (a Taunt stopping the
            // repeated status move) is the injected one, not the user's own (R-M11-108).
            let instructed = instructed_next.as_ref() == Some(&user);
            if instructed {
                *instructed_next = None;
            }
            // An intercepting Pursuit whose user could not move (`cant|user|par`): the
            // switch it held up still goes on inside this step (R-M11-118).
            if let Some(pursued) = pursuit_intercept.take() {
                *pursuit_held_switch = Some(pursued);
            }
            let action = current(out, user);
            action.cant = Some(reason);
            action.hit = false;
            action.instructed |= instructed;
        }
    }

    /// Bide's release (`-end|user|move: Bide`, Gen 1 `-end|user|Bide`), not its silent
    /// removal after: the holder's action, whose hit the damage that follows is.
    pub(super) fn on_bide_released(&mut self, event: &Value) {
        let out = &mut self.out;
        if let Some(user) = who_from_text(&event["args"][0]) {
            current(out, user).move_name = Some("Bide".into());
        }
    }

    /// A Pledge that waits does nothing at all (`-waiting`): no roll, no hit.
    pub(super) fn on_waiting(&mut self) {
        let out = &mut self.out;
        if let Some(action) = out.last_mut() {
            action.failed = true;
            action.no_target = true;
            action.hit = false;
        }
    }

    /// A `-disableslot`: the slot the action disabled.
    pub(super) fn on_disableslot(&mut self, event: &Value) {
        let out = &mut self.out;
        if let Some(action) = out.last_mut() {
            action.disabled_slot = event["slot"].as_u64().map(|slot| slot as usize);
        }
    }

    /// No Pokémon left to aim at (`-notarget`: the target fainted earlier in the turn and
    /// nobody replaced it): the move draws nothing, like a failure.
    pub(super) fn on_notarget(&mut self, event: &Value) {
        let out = &mut self.out;
        if let (Some(action), Some(user)) = (out.last_mut(), who(&event["pokemon"]))
            && action.user == user
        {
            action.failed = true;
            action.no_target = true;
            action.hit = false;
        }
    }

    /// Gen 1-3 print no `-fail` when a move's `onTry` fails; Fake Out leaves its hint.
    /// Gen 1: a confusion self-hit behind a Substitute that hurts nothing on the user's
    /// side is only a hint too. The same hint follows a crash behind a Substitute (Hi
    /// Jump Kick), which comes after the move line; a self-hit comes before any.
    pub(super) fn on_hint(&mut self, event: &Value) {
        let out = &mut self.out;
        let text = event["text"].as_str().unwrap_or("");
        if let Some(action) = out.last_mut() {
            if action.move_name.is_some() && text.contains("only works on your first turn out") {
                action.failed = true;
            }
            if action.move_name.is_some() && text.ends_with(" Shell Side Arm") {
                action.physical_hint = Some(text.starts_with("Physical"));
            }
            if action.move_name.is_none() && text.contains("hurts itself due to confusion") {
                action.cant = Some("confusion".into());
                action.hit = false;
            }
        }
    }

    /// A Pokémon the action dragged in.
    pub(super) fn on_drag(&mut self, event: &Value) {
        let Self { out, dragging, .. } = self;
        if let (Some(action), Some(entrant)) = (out.last_mut(), who(&event["pokemon"])) {
            action.dragged_in.push(entrant);
            action
                .berry_draws_at_drag
                .get_or_insert(action.berry_draws.len());
            *dragging = true;
        }
    }
}
