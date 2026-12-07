//! `DecisionReader`: the log read event by event — the state kept from one event to the next, the
//! marks one event takes off it, and each kind of line sent to its reading.

use pokemon_battle_engine::engine::PriorityChance;
use serde_json::Value;

use crate::support::LogReading;
use crate::support::scenario::model::{
    ActionOracle, BerryDraw, CONFUSION_BERRIES, Who, berry_eaten, confusion_berry_eaten, flung,
};

/// What `extract_decisions_with` keeps as it reads the log event by event.
pub(super) struct DecisionReader<'a> {
    pub(super) events: &'a [Value],
    pub(super) reading: &'a LogReading,
    pub(super) flinches: &'a dyn Fn(&Who, Option<&str>) -> Option<bool>,
    pub(super) stat_stuck: &'a dyn Fn(&Who, &str, bool) -> bool,
    pub(super) out: Vec<ActionOracle>,
    /// `-crit|<target>` precedes the hit it belongs to; it is attached when that target's damage
    /// (HP or Substitute) is reported. A spread move reports every target's `-crit` before any
    /// damage (Showdown computes all the damage first), so the crit is matched by target.
    pub(super) pending_crits: Vec<Who>,
    /// A cure announced by Heal Bell / Shed Skin / Natural Cure is not the actor waking up: the
    /// side it covers (Heal Bell cures its user's team only; a foe thawing right after is its
    /// own thaw).
    pub(super) announced_cure: Option<usize>,
    /// After the `residual` marker nothing is an action's outcome any more.
    pub(super) in_residual: bool,
    /// A Pokémon dragged in by the current action (Roar, Dragon Tail, Red Card) takes its entry
    /// hazards inside that action.
    pub(super) dragging: bool,
    /// So does the one whose switch an intercepting Pursuit held up (§15.11): the switch goes on
    /// inside the Pursuit's step — Gen 2-4 even after the Pursuit knocked the Pokémon out. The
    /// Pokémon Pursuit struck: its own position's entrant is that switch, not another one's — a
    /// Gen 5+ switch the knock-out cancelled leaves the next entrant to another action (R-M11-117).
    pub(super) pursuit_held_switch: Option<Who>,
    pub(super) pursued_entrant: Option<Who>,
    /// The holder whose Synchronize just announced it passes a status back.
    pub(super) synchronizing: Option<Who>,
    /// The Pokémon whose own ability just announced a stat change (`-ability|p|Justified|boost`):
    /// the stage changes on it that follow are the ability's, not the move's secondary.
    pub(super) ability_stat_change: Option<Who>,
    /// An item used up (`-enditem|p|X` with no `[from]`: Snowball, Weakness Policy …): the stat
    /// changes that follow on its holder are the item's, no secondary's.
    pub(super) item_stat_change: Option<Who>,
    /// The Pokémon an Instruct just told to use its move again (`-singleturn|p|move: Instruct`).
    pub(super) instructed_next: Option<Who>,
    /// The Pokémon whose Magic Coat is up this turn (`-singleturn|p|move: Magic Coat`).
    pub(super) magic_coat_up: Vec<Who>,
    pub(super) instructed_chances: Vec<PriorityChance>,
    /// Cotton Down's `-ability|holder|Cotton Down` and the stat drops right after it, on any
    /// Pokémon: the ability's, not the move's secondary (DESIGN.md R269).
    pub(super) cotton_down: bool,
    /// Powder blowing up the user's Fire move (`-activate|user|move: Powder`): the silent
    /// `-damage` on the user that follows is the action's HP commit (DESIGN.md R275).
    pub(super) powder_blowup: Option<Who>,
    /// The Pokémon that just ate a berry (`-enditem|p|Berry|[eat]`): the cure that follows is
    /// the berry's, not a wake-up or a thaw of its own.
    pub(super) ate_berry: Option<Who>,
    /// The Pokémon that just ate a confusion berry: its `-start|p|confusion` (after the heal) is
    /// the berry's.
    pub(super) confusion_berry: Option<Who>,
    /// The Pokémon that just ate a berry, and the berry: a stage change right after is the
    /// berry's.
    pub(super) eaten_berry: Option<(Who, String)>,
    /// The Pokémon a switch (not a drag) brought in since the last move: its switch-in is not
    /// part of an action.
    pub(super) entrant: Option<Who>,
    /// `-activate|target|move: Pursuit`: the next Pursuit strikes this Pokémon as it switches out.
    pub(super) pursuit_intercept: Option<Who>,
    /// A berry Fling threw and the Pokémon it struck, who eats it with no `-enditem` of its own:
    /// the thrower's `-enditem|user|X Berry|[from] move: Fling` only follows at the `Update`, so
    /// it is read ahead as the move starts.
    pub(super) flung_berry: Option<(Who, String)>,
    /// The Pokémon whose *curing* ability just announced itself (`-activate|p|ability: Vital
    /// Spirit`): a cure right after is the ability's (its `Update`), not a wake-up of its own. A
    /// `-activate` of any other ability (Quick Draw's priority chance) says nothing about a cure
    /// that follows (DESIGN.md R-M8-49).
    pub(super) ability_announced: Option<Who>,
}

/// The marks `DecisionReader::prepare` took off the state for one event, read by its arm.
pub(super) struct Recent {
    pub(super) after_ability: Option<Who>,
    pub(super) after_synchronize: Option<Who>,
    pub(super) ability_boosting: Option<Who>,
    pub(super) item_boosting: Option<Who>,
    pub(super) cotton_down_drops: bool,
    pub(super) berry_eater: Option<Who>,
}

pub(super) fn who(v: &Value) -> Option<Who> {
    serde_json::from_value::<Who>(v.clone()).ok()
}

pub(super) fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

/// `-crit|<target>` precedes the hit it belongs to; it is attached when that target's damage
/// (HP or Substitute) is reported. A spread move reports every target's `-crit` before any
/// damage (Showdown computes all the damage first), so the crit is matched by target.
pub(super) fn take_crit(pending: &mut Vec<Who>, target: &Who) -> bool {
    match pending.iter().position(|p| p == target) {
        Some(index) => {
            pending.remove(index);
            true
        }
        None => false,
    }
}

/// `args` entries are raw protocol fields such as `p2a: Mew`.
pub(in crate::support::scenario) fn who_from_text(value: &Value) -> Option<Who> {
    let text = value.as_str()?;
    let (position, name) = text.split_once(": ")?;
    let side = match position.chars().nth(1)? {
        '1' => 0,
        '2' => 1,
        _ => return None,
    };
    let slot = position.chars().nth(2).map(|c| usize::from(c as u8 - b'a'));
    Some(Who {
        side,
        slot,
        name: name.to_string(),
    })
}

impl<'a> DecisionReader<'a> {
    pub(super) fn new(
        events: &'a [Value],
        reading: &'a LogReading,
        flinches: &'a dyn Fn(&Who, Option<&str>) -> Option<bool>,
        stat_stuck: &'a dyn Fn(&Who, &str, bool) -> bool,
    ) -> Self {
        Self {
            events,
            reading,
            flinches,
            stat_stuck,
            out: Vec::new(),
            pending_crits: Vec::new(),
            announced_cure: None,
            in_residual: false,
            dragging: false,
            pursuit_held_switch: None,
            pursued_entrant: None,
            synchronizing: None,
            ability_stat_change: None,
            item_stat_change: None,
            instructed_next: None,
            magic_coat_up: Vec::new(),
            instructed_chances: Vec::new(),
            cotton_down: false,
            powder_blowup: None,
            ate_berry: None,
            confusion_berry: None,
            eaten_berry: None,
            entrant: None,
            pursuit_intercept: None,
            flung_berry: None,
            ability_announced: None,
        }
    }

    /// Reads one event.
    pub(super) fn read(&mut self, position: usize, event: &Value) {
        let kind = event["kind"].as_str().unwrap_or("");
        let Some(recent) = self.prepare(position, event) else {
            return;
        };
        let events = self.events;
        let stat_stuck = self.stat_stuck;
        match kind {
            "move" => self.on_move(event),
            "cant" => self.on_cant(event),
            "curestatus"
                if recent.berry_eater.is_some() && recent.berry_eater == who(&event["pokemon"]) => {
            }
            "enditem" if berry_eaten(event).is_some() => self.on_berry_eaten(event),
            "enditem"
                if event["args"].get(2).is_none()
                    && !matches!(
                        event["args"][1].as_str(),
                        Some("Focus Sash" | "Micle Berry")
                    ) =>
            {
                self.on_item_used_up(event)
            }
            "enditem" if event["args"][1] == "Focus Sash" && event["args"].get(2).is_none() => {
                self.on_focus_sash_held(event)
            }
            "enditem"
                if event["args"][1] == "Focus Sash"
                    && event["args"].as_array().is_some_and(|args| {
                        args.iter().any(|arg| {
                            matches!(
                                arg.as_str(),
                                Some(
                                    "[from] move: Knock Off"
                                        | "[from] move: Thief"
                                        | "[from] move: Covet"
                                )
                            )
                        })
                    }) =>
            {
                self.on_focus_sash_taken(event)
            }
            "curestatus" => self.on_curestatus(position, event, recent),
            "activate" | "end"
                if {
                    let args = event["args"].as_array().cloned().unwrap_or_default();
                    args.get(1)
                        .and_then(Value::as_str)
                        .is_some_and(|w| w.ends_with("Substitute"))
                } =>
            {
                self.on_substitute_struck(event)
            }
            "end"
                if {
                    let args = event["args"].as_array().cloned().unwrap_or_default();
                    matches!(
                        args.get(1).and_then(Value::as_str),
                        Some("move: Bide" | "Bide")
                    ) && args.get(2).and_then(Value::as_str) != Some("[silent]")
                } =>
            {
                self.on_bide_released(event)
            }
            "activate" if event["args"].get(1).and_then(Value::as_str) == Some("move: Powder") => {
                self.on_powder(event)
            }
            "waiting" => self.on_waiting(),
            "singleturn" => self.on_singleturn(event),
            "activate" => self.on_activate(position, event),
            "crit" => self.on_crit(event),
            "endability" => self.on_endability(event),
            "ability" => self.on_ability(event),
            "fail" if event["detail"].as_str() == Some("heal") => self.on_heal_failed(event),
            "fail" => self.on_fail(event, recent),
            "disableslot" => self.on_disableslot(event),
            "notarget" => self.on_notarget(event),
            "message" => self.on_message(event),
            "hint" => self.on_hint(event),
            // A drag after the residual (a Red Card a foreseen attack set off) is the residual's
            // (`residual_drag_tape`), not the last action's (R-M8-141).
            "drag" if self.in_residual => {}
            "drag" => self.on_drag(event),
            "hitcount" => self.on_hitcount(event),
            "miss" => self.on_miss(event),
            "immune" => self.on_immune(event),
            "damage"
                if self.powder_blowup.is_some()
                    && self.powder_blowup.as_ref() == who(&event["pokemon"]).as_ref() =>
            {
                self.on_powder_damage(event)
            }
            "damage" => self.on_damage(event),
            "boost" | "unboost"
                if recent.ability_boosting.is_some()
                    && recent.ability_boosting == who(&event["pokemon"]) =>
            {
                self.on_ability_boost(recent)
            }
            // Cotton Down's drops on everyone else, a Contrary Pokémon's turned into a raise
            // (`-boost`) mid-run (R-M11-169).
            "boost" | "unboost" if recent.cotton_down_drops => self.cotton_down = true,
            // Gen 1's raise of a stat at 999 (a drop of one at 1) prints the change and then its
            // echo the other way by 1 (the gen1 `boost`): the echo is the same change's, no effect
            // of its own — not an Aurora Beam drop after a Rage boost (R-M9-42).
            "boost" | "unboost"
                if position > 0 && {
                    let previous = &events[position - 1];
                    let raised = previous["kind"] == "boost";
                    previous["kind"] != event["kind"]
                        && matches!(previous["kind"].as_str(), Some("boost" | "unboost"))
                        && previous["pokemon"] == event["pokemon"]
                        && previous["stat"] == event["stat"]
                        && event["amount"].as_u64() == Some(1)
                        && who(&event["pokemon"]).is_some_and(|target| {
                            stat_stuck(&target, event["stat"].as_str().unwrap_or(""), raised)
                        })
                } => {}
            "block"
                if event["detail"]
                    .as_str()
                    .is_some_and(|detail| detail.starts_with("ability: Sweet Veil")) =>
            {
                self.on_block(event)
            }
            "status" | "boost" | "unboost" | "heal" => self.on_status_stage_or_heal(event, recent),
            "start" => self.on_start(event),
            "item" => self.on_item(event),
            _ => {}
        }
    }

    /// The marks one event takes off the state and its guards before the main match: `None`
    /// when the event is read there already (`continue` in the loop it was).
    fn prepare(&mut self, position: usize, event: &Value) -> Option<Recent> {
        let events = self.events;
        let Self {
            out,
            in_residual,
            pursuit_held_switch,
            pursued_entrant,
            synchronizing,
            ability_stat_change,
            item_stat_change,
            cotton_down,
            ate_berry,
            confusion_berry,
            eaten_berry,
            entrant,
            flung_berry,
            ability_announced,
            ..
        } = self;
        let kind = event["kind"].as_str().unwrap_or("");
        match kind {
            "switch" => {
                *entrant = who(&event["pokemon"]);
                *pursued_entrant = pursuit_held_switch
                    .take()
                    .filter(|pursued| {
                        entrant.as_ref().is_some_and(|entrant| {
                            entrant.side == pursued.side && entrant.slot == pursued.slot
                        })
                    })
                    .and(entrant.clone());
            }
            // The turn's end: its replacements are nobody's Pursuit.
            "move" | "cant" | "turn" | "upkeep" => {
                *entrant = None;
                *pursuit_held_switch = None;
                *pursued_entrant = None;
            }
            // Bide's release (`-end|user|move: Bide`, no `move` line) starts its holder's action
            // too: a confusion berry the release fed an entrant is the action's (R-M11-193).
            "end"
                if matches!(event["args"][1].as_str(), Some("move: Bide" | "Bide"))
                    && event["args"][2].as_str() != Some("[silent]") =>
            {
                *entrant = None;
                *pursuit_held_switch = None;
                *pursued_entrant = None;
            }
            _ => {}
        }
        if kind == "move" {
            *flung_berry = (text(&event["move"]) == "Fling")
                .then(|| flung(&events[position + 1..], &event["target"]))
                .flatten();
        }
        let after_ability = ability_announced.take();
        let after_synchronize = synchronizing.take();
        let ability_boosting = ability_stat_change.take();
        // Gulp Missile spits at the attacker (`-damage|p|…|[from] ability: Gulp Missile`) and an
        // Arrokuda's catch drops its Defense on the next line (`-unboost|p|def|1`, no `[from]`):
        // the ability's, not a stat change of the attacker's own move — an Ancient Power's boost
        // that did not come (R-M11-72).
        if kind == "damage" && event["from"].as_str() == Some("[from] ability: Gulp Missile") {
            *ability_stat_change = who(&event["pokemon"]);
        }
        let item_boosting = item_stat_change.take();
        let cotton_down_drops = std::mem::take(cotton_down);
        let berry_eater = ate_berry.take();
        let confusion_berry_eater = confusion_berry.take();
        let previous_berry = eaten_berry.take().or_else(|| {
            // The flung berry's own stage change follows the throw's damage — a drop where
            // Contrary turned it, right before the throw's `-enditem|user|Starf Berry|[from] move:
            // Fling` (Fling's `onHit` eats it first; the hit's reactions come after, R-M11-243).
            let before_throw = flung_berry.as_ref().is_some_and(|(_, berry)| {
                events.get(position + 1).is_some_and(|next| {
                    next["kind"] == "enditem"
                        && next["args"][1].as_str() == Some(berry.as_str())
                        && next["args"][2] == "[from] move: Fling"
                })
            });
            (kind == "boost" || (kind == "unboost" && before_throw))
                .then(|| flung_berry.take())
                .flatten()
                .filter(|(target, _)| who(&event["pokemon"]).as_ref() == Some(target))
        });
        *eaten_berry = berry_eaten(event);
        if event["args"][2] == "[from] stealeat"
            && let Some((eater, _)) = &eaten_berry
            && let Some(action) = out.last_mut()
        {
            action.stolen_berry = Some(eater.clone());
        }
        if let Some(eater) = confusion_berry_eaten(event) {
            *confusion_berry = Some(eater);
        } else if kind == "heal"
            && confusion_berry_eater.is_some()
            && who(&event["pokemon"]) == confusion_berry_eater
        {
            *confusion_berry = confusion_berry_eater.clone();
        } else if kind == "heal"
            && event["from"].as_str().is_some_and(|from| {
                from.strip_prefix("[from] item: ")
                    .is_some_and(|berry| CONFUSION_BERRIES.contains(&berry))
            })
        {
            // A confusion berry Fling threw: no `-enditem` of the eater's own, its heal names it
            // (when it heals: a throw an Ice Face took leaves the target at full HP, below).
            *confusion_berry = who(&event["pokemon"]);
        }
        // A confusion berry Fling threw at a Pokémon at full HP heals nothing, so no heal names
        // it: the struck Pokémon's confusion is the berry's all the same (an Ice Face that took
        // the throw, R-M11-229).
        let flung_confusion = flung_berry
            .as_ref()
            .filter(|(_, berry)| CONFUSION_BERRIES.contains(&berry.as_str()))
            .map(|(target, _)| target.clone());
        if kind == "start"
            && !*in_residual
            && event["args"][1] == "confusion"
            && let Some(eater) = confusion_berry_eater
                .or(flung_confusion)
                .filter(|eater| who_from_text(&event["args"][0]).as_ref() == Some(eater))
        {
            if entrant.as_ref() != Some(&eater)
                && let Some(action) = out.last_mut()
            {
                let hits = action.crits.len();
                action
                    .berry_draws
                    .push((eater.clone(), hits, BerryDraw::Confusion));
                action.applied.push((eater, "start:confusion".into()));
            }
            return None;
        }
        // A pinch berry's stat change right after it was eaten (`-boost|p|atk|1|[from] item:
        // Liechi Berry`) is not the move's; Starf Berry's names the stat it drew.
        if !*in_residual
            && let Some((eater, draw)) = BerryDraw::berry_boost(previous_berry.as_ref(), event)
        {
            if let Some(draw) = draw
                && entrant.as_ref() != Some(&eater)
                && let Some(action) = out.last_mut()
            {
                let hits = action.crits.len();
                action.berry_draws.push((eater, hits, draw));
            }
            return None;
        }
        // An item's own stat change (`-boost|p|spa|1|[from] item: Absorb Bulb`, Weakness Policy,
        // a berry eaten after a hit) is not the move's either (DESIGN.md R198).
        if matches!(kind, "boost" | "unboost")
            && event["from"]
                .as_str()
                .is_some_and(|from| from.starts_with("[from] item: "))
        {
            return None;
        }
        if kind == "residual" {
            *in_residual = true;
            return None;
        }
        if kind == "turn" {
            *in_residual = false;
        }
        // (A foreseen attack's strike reports its own `-miss`, `-immune`, `-crit` there too:
        // `extract_future_strikes` reads them, DESIGN.md R277.)
        if *in_residual
            && matches!(
                kind,
                "damage"
                    | "heal"
                    | "status"
                    | "curestatus"
                    | "boost"
                    | "unboost"
                    | "start"
                    | "miss"
                    | "immune"
                    | "crit"
            )
        {
            return None;
        }
        // A foreseen attack striking a Substitute in the residual is the strike's, not the
        // last action's (R-M8-84).
        if *in_residual
            && matches!(kind, "activate" | "end")
            && event["args"][1]
                .as_str()
                .is_some_and(|what| what.ends_with("Substitute"))
        {
            return None;
        }
        // So is a hold on 1 HP against it (`ShownHolds`, R-M10-41): a Focus Band's, Sturdy's, a
        // Focus Sash's (`-enditem|p|Focus Sash` with no `[from]`, R-M11-30).
        if *in_residual
            && ((kind == "activate" && event["args"][1] == "item: Focus Band")
                || (kind == "ability"
                    && event["args"][1] == "Sturdy"
                    && event["args"].get(2).is_none())
                || (kind == "enditem"
                    && event["args"][1] == "Focus Sash"
                    && event["args"].get(2).is_none())
                // The user's Toxic Chain on the target it struck (R-M11-33).
                || (kind == "status"
                    && event["from"]
                        .as_str()
                        .is_some_and(|f| f.contains("ability: Toxic Chain"))))
        {
            return None;
        }
        Some(Recent {
            after_ability,
            after_synchronize,
            ability_boosting,
            item_boosting,
            cotton_down_drops,
            berry_eater,
        })
    }
}
