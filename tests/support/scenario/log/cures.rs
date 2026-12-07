//! The reader's cures: whose a `-curestatus` is.

use serde_json::Value;

use crate::support::scenario::current;
use crate::support::scenario::log::reader::{DecisionReader, Recent, text, who};
use crate::support::scenario::model::{flung, own_action_follows};

impl<'a> DecisionReader<'a> {
    /// A `-curestatus`: a cure of the action's, or a wake-up or thaw of the Pokémon's own.
    pub(super) fn on_curestatus(&mut self, position: usize, event: &Value, recent: Recent) {
        let events = self.events;
        let reading = self.reading;
        let Recent {
            after_ability,
            berry_eater,
            ..
        } = recent;
        let Self {
            out,
            announced_cure,
            ..
        } = self;
        let status = text(&event["status"]);
        let from = event["from"].as_str().unwrap_or("");
        // Gen 3-4 (issues.md I63): an uproar wakes the sleeper as it is about to move —
        // no wake-up of its own (`sleep_duration_hint`).
        if from == "[from] move: Uproar"
            && let Some(woken) = who(&event["pokemon"])
        {
            current(out, woken.clone())
                .applied
                .push((woken, format!("uproar:{status}")));
            return;
        }
        if status == "frz"
            && let Some(cured) = who(&event["pokemon"])
        {
            // Thawed by the hit of the move in progress (a Fire move, Scald …): the
            // frame checks it, no action of its own. A move that is Fire only as it is
            // used (Hidden Power, Weather Ball …) is not in `thawing_moves`: a thaw that
            // does not start the cured Pokémon's own action (`own_action_follows`) is that
            // hit's too (R-M9-52). Where its own action does follow, the thaw
            // roll planned there asks the engine whether it is still frozen.
            if let Some(action) = out.last_mut()
                && action.user != cured
                && action.damages.iter().any(|(who, _)| *who == cured)
                && (action
                    .move_name
                    .as_ref()
                    .is_some_and(|m| reading.thawing_moves.contains(m))
                    || (from == "[msg]"
                        && berry_eater.as_ref() != Some(&cured)
                        && !own_action_follows(&events[position + 1..], &cured)))
            {
                action.thawed.push(cured);
                return;
            }
            // Thawed by the berry a Fling just threw at it (Aspear Berry: the flung
            // berry's effect, `[msg]` like a thaw roll, before the thrower's
            // `-enditem`): the frame checks it, no action of its own (R-M8-139). After
            // that `-enditem`, or with no berry flung, it is the target's own thaw roll as
            // its action starts (a Gen 9 Dunsparce after a Miracle Seed, R-M10-67).
            if let Some(action) = out.last_mut()
                && action.user != cured
                && action.move_name.as_deref() == Some("Fling")
                && action.damages.iter().any(|(who, _)| *who == cured)
                && flung(&events[position + 1..], &event["pokemon"]).is_some()
            {
                return;
            }
            // Gen 2: thawed by its own `defrost` move once it landed.
            if out
                .last()
                .is_some_and(|action| action.user == cured && action.move_name.is_some())
            {
                return;
            }
            // Gen 3+: its `defrost` move thaws it as the move starts (`[from] move:`),
            // which is not the thaw roll.
            if from.starts_with("[from] move:") {
                current(out, cured).defrosted = true;
                return;
            }
        }
        // Woken by the berry a Fling just threw at it (a Chesto Berry: `[msg]` like a
        // wake-up of its own, before the thrower's `-enditem`), as an Aspear Berry's thaw
        // above: the frame checks it, no action of its own (R-M11-167).
        if status == "slp"
            && let Some(cured) = who(&event["pokemon"])
            && let Some(action) = out.last()
            && action.user != cured
            && action.move_name.as_deref() == Some("Fling")
            && action.damages.iter().any(|(who, _)| *who == cured)
            && flung(&events[position + 1..], &event["pokemon"]).is_some()
        {
            return;
        }
        // A wake-up or thaw of its own says `[msg]`; a `[silent]` cure is an effect's (Gen 1
        // Haze curing the foe, R-M8-93).
        let by_effect = announced_cure
            .is_some_and(|side| who(&event["pokemon"]).is_some_and(|w| w.side == side))
            || from == "[silent]"
            || from.contains("ability:")
            || from.contains("item:")
            || (after_ability.is_some() && after_ability == who(&event["pokemon"]));
        // Cured by the move in progress (Purify on it; a Worry Seed Metronome called): the
        // sleep or freeze ended without a wake-up or thaw of its own. Not a status the
        // move does not cure: a freeze the Worry Seed target thaws from at its own
        // BeforeMove is its thaw (R-M8-103).
        // Nor a foe's cure within a move on the user's own side (a frozen foe thawing at
        // its BeforeMove after the user's Jungle Healing, R-M8-113), nor one after the
        // move failed (`-fail|user`: a Purify at a target with no status cured nothing;
        // the frozen foe that thaws next is thawing at its own BeforeMove, R-M11-55).
        if let Some(cured) = who(&event["pokemon"])
            && let Some(action) = out.last_mut()
            && action.user != cured
            && !action.failed
            && action
                .used_move()
                .and_then(|m| reading.curing_moves.get(m))
                .is_some_and(|only| only.is_none_or(|only| only == status))
            && !(cured.side != action.user.side
                && action
                    .used_move()
                    .is_some_and(|m| reading.own_side_curing_moves.contains(m)))
        {
            action.applied.push((cured, format!("curestatus:{status}")));
            return;
        }
        // Psycho Shift cures its user once the status passed on (`source.cureStatus()`,
        // `[msg]` like a wake-up): a sleeper's, through Sleep Talk, is the move's, not a
        // wake-up of its own (R-M8-141).
        if let Some(cured) = who(&event["pokemon"])
            && out.last().is_some_and(|action| {
                action.user == cured
                    && action.used_move().map(String::as_str) == Some("Psycho Shift")
            })
        {
            return;
        }
        if matches!(status.as_str(), "slp" | "frz")
            && !by_effect
            && let Some(user) = who(&event["pokemon"])
        {
            current(out, user).cured = Some(status);
        }
    }
}
