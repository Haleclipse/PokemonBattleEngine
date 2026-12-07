//! The reader's items: a berry eaten, an item used up, a Focus Sash that held or was taken, an
//! item that changed hands.

use serde_json::Value;

use crate::support::scenario::log::decisions::hands_over_an_ability;
use crate::support::scenario::log::reader::DecisionReader;
use crate::support::scenario::model::{STATUS_CURING_BERRIES, berry_eaten};
use crate::support::scenario::who_from_text;

impl<'a> DecisionReader<'a> {
    /// A berry eaten (`-enditem|p|Berry|[eat]`).
    pub(super) fn on_berry_eaten(&mut self, event: &Value) {
        let ate_berry = &mut self.ate_berry;
        // Only a berry that cures a status: the `-curestatus` after a Micle Berry
        // eaten at a pinch is the eater's own thaw as its action starts (R-M11-175).
        *ate_berry = berry_eaten(event)
            .filter(|(_, berry)| STATUS_CURING_BERRIES.contains(&berry.as_str()))
            .map(|(eater, _)| eater);
    }

    /// A Focus Sash that held (no `[from]`: one taken by Knock Off or a thief says so).
    /// An item used up whose stat change follows (Weakness Policy, Throat Spray …) — not
    /// a Micle Berry's: its `-enditem` is the eaten berry's accuracy boost spent as a move
    /// checks it, and a stage change after it is the move's (Acupressure's, R-M11-244).
    pub(super) fn on_item_used_up(&mut self, event: &Value) {
        let item_stat_change = &mut self.item_stat_change;
        *item_stat_change = event["args"].get(0).and_then(who_from_text);
    }

    /// A Focus Sash that held.
    pub(super) fn on_focus_sash_held(&mut self, event: &Value) {
        let out = &mut self.out;
        if let (Some(action), Some(holder)) =
            (out.last_mut(), event["args"].get(0).and_then(who_from_text))
        {
            action.focus_sash_held.push(holder);
        }
    }

    /// Taken by the action's Knock Off, Thief or Covet (`-enditem|p|Focus Sash|[silent]|[from]
    /// move: Thief`, R-M11-230).
    pub(super) fn on_focus_sash_taken(&mut self, event: &Value) {
        let out = &mut self.out;
        if let (Some(action), Some(holder)) =
            (out.last_mut(), event["args"].get(0).and_then(who_from_text))
        {
            action.focus_sash_knocked_off.push(holder);
        }
    }

    /// `-item|user|item|[from] move: Thief|[of] target`: Gen 2 Thief's secondary took the
    /// target's item; `[from] ability: Magician`: the actor's Magician did.
    pub(super) fn on_item(&mut self, event: &Value) {
        let out = &mut self.out;
        let args = event["args"].as_array().cloned().unwrap_or_default();
        let from = |source: &str| args.iter().any(|arg| arg.as_str() == Some(source));
        let of = args.iter().find_map(|arg| {
            arg.as_str()?
                .strip_prefix("[of] ")
                .and_then(|of| who_from_text(&Value::String(of.to_string())))
        });
        if from("[from] ability: Magician")
            && let Some(action) = out.last_mut()
        {
            action.magician_from = of.clone();
        }
        // `-item||<item>|[from] ability: Frisk|[of] holder`: a Gen 4-5 Frisk the action's
        // move handed over (R-M11-123).
        if from("[from] ability: Frisk")
            && let Some(holder) = of.clone()
            && let Some(item) = args.get(1).and_then(Value::as_str)
            && let Some(action) = out.last_mut()
            && hands_over_an_ability(action)
        {
            action.frisked.push((holder, item.to_string()));
        }
        if from("[from] move: Thief")
            && let Some(target) = of
            && let Some(action) = out.last_mut()
        {
            action.secondary_applied = true;
            action
                .secondary_on
                .push((target, "stolen".to_string(), action.crits.len()));
        }
    }
}
