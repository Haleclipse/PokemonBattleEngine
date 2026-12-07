//! What the oracle's log tells of each action (`ActionOracle`): who acted, the moves called and
//! their outcomes.

use pokemon_battle_engine::engine::PriorityChance;
use serde::Deserialize;
use serde_json::Value;

use crate::support::BerryDraw;
use crate::support::scenario::log::who_from_text;

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Who {
    pub side: usize,
    pub slot: Option<usize>,
    pub name: String,
}

/// Whether a `[from] <source>` names an effect Showdown runs as an action of its own
/// (`runMove`: a combined Pledge's promotion, Round's, Dancer) rather than a called move inside
/// the same action (`useMove`: Metronome, Magic Coat, Snatch …). A dance is read as the
/// dancer's own action (`ActionOracle::danced`), which the replay plans after the one it
/// follows.
pub(in crate::support::scenario) fn acts_on_its_own(from: &str) -> bool {
    from.contains("Fire Pledge")
        || from.contains("Grass Pledge")
        || from.contains("Water Pledge")
        || from.contains("move: Round")
        || from.contains("ability: Dancer")
}

/// A move an action called (`[from] …`): who used it, and its name.
#[derive(Debug, Clone, PartialEq)]
pub struct CalledMove {
    pub user: Who,
    pub name: String,
    /// Where its `move` line says it went.
    pub target: Option<Who>,
    /// What called it (`[from] move: Mirror Move`, `[from] Magic Coat`, `[from] ability: Magic
    /// Bounce`), as its `move` line says.
    pub from: Option<String>,
    /// Where its stretch of the action starts in the action's `missed`, `immune` and `applied`
    /// (their lengths as its `move` line came): what it did is reported from there to the next
    /// called move's start. Two foes sending one spread move back each strike the same
    /// Pokémon, each with its own checks (R-M8-176).
    pub outcomes_from: (usize, usize, usize),
    /// The Lightning Rod / Storm Drain holder that drew it (`ActionOracle::redirected_by`).
    pub redirected_by: Option<Who>,
}

impl CalledMove {
    pub(in crate::support::scenario) fn new(
        user: Who,
        name: String,
        target: Option<Who>,
        from: Option<String>,
        action: &ActionOracle,
    ) -> Self {
        CalledMove {
            user,
            name,
            target,
            from,
            outcomes_from: (
                action.missed.len(),
                action.immune.len(),
                action.applied.len(),
            ),
            redirected_by: None,
        }
    }
}

/// What the called move `called[index]` of an action did: its stretch of the action's misses,
/// immunities and effects.
pub(in crate::support::scenario) struct CalledOutcomes<'a> {
    pub(in crate::support::scenario) missed: &'a [Who],
    pub(in crate::support::scenario) immune: &'a [Who],
    pub(in crate::support::scenario) applied: &'a [(Who, String)],
}

pub(in crate::support::scenario) fn called_outcomes(
    action: &ActionOracle,
    index: usize,
) -> CalledOutcomes<'_> {
    let (missed, immune, applied) = action.called[index].outcomes_from;
    let end = action.called.get(index + 1).map_or(
        (
            action.missed.len(),
            action.immune.len(),
            action.applied.len(),
        ),
        |next| next.outcomes_from,
    );
    CalledOutcomes {
        missed: &action.missed[missed..end.0],
        immune: &action.immune[immune..end.1],
        applied: &action.applied[applied..end.2],
    }
}

/// One action as Showdown reported it. An action starts at a `move`, a `cant`, a confusion
/// `activate`, or a sleep / freeze `curestatus`; everything that follows for the same user
/// belongs to it until the next action starts.
#[derive(Debug, Clone)]
pub struct ActionOracle {
    pub user: Who,
    pub move_name: Option<String>,
    /// The move was a Z status move (`move|p|Z-Attract|…|[anim]Attract`): its Z effect comes
    /// before its hit steps.
    pub z_status: bool,
    /// The user took its move's crash damage (High Jump Kick hitting no target).
    pub crashed: bool,
    /// The user fell to what its move dealt it after the hits (recoil, Life Orb, Mind Blown's
    /// self damage), which cuts no hit sequence short.
    pub fell_after_move: bool,
    /// The `move` event's target: where a single-target move actually went after execution-time
    /// retargeting (Follow Me, Lightning Rod, a fainted target).
    pub move_target: Option<Who>,
    /// The target the action's own `move` line named — not a called move's, which `move_target`
    /// takes (a Magic Bounce's reflection names the reflected move's user): where a random target
    /// drawn before BeforeMove went (an Encore's override, R-M10-73).
    pub own_target: Option<Who>,
    /// Gen 1 Mimic's draw among the target's move slots (`this.sample(target.moves)`, DESIGN.md
    /// §42.5): the move it learned, from the log's `-start|…|Mimic|<move>` line. `None` while
    /// Mimic failed (nothing to learn).
    pub mimicked: Option<String>,
    /// A `-fail` on the user named its move (`-fail|p|move: Ally Switch`): the move's own
    /// handler refused after `PrepareHit` went through — a bare `-fail|p` is `PrepareHit`'s.
    pub fail_named_the_move: bool,
    /// Showdown `cant` reason (par / slp / frz / flinch), or `confusion` for a self-hit.
    pub cant: Option<String>,
    /// The holder a TryMove stopper's `cant|holder|ability: Damp|move|[of] user` names.
    pub cant_holder: Option<Who>,
    pub hit: bool,
    /// One entry per hit that reached the target (HP or Substitute): was it a critical hit?
    pub crits: Vec<bool>,
    /// Aligned with `crits`: did that hit land on a Substitute? (Showdown rolls no
    /// secondary for the target behind it.)
    pub substitute_hits: Vec<bool>,
    /// Aligned with `crits`: the Pokémon each hit reached. A spread move reports a Substitute
    /// hit on one target before the other targets' damage (Showdown settles Substitutes first),
    /// so the plan reads each target's hits by target.
    pub hit_targets: Vec<Option<Who>>,
    /// Aligned with `crits`: the HP a hit left its target at (none for a Substitute's hit).
    pub hit_hp: Vec<Option<u16>>,
    /// `-activate|snatcher|move: Snatch|[of] user`: the Pokémon that took the action's move.
    pub snatched_by: Option<Who>,
    /// Aligned with `crits`: the HP the target had as the hit came, as the action's lines last
    /// showed it — an earlier hit, or a berry the `Update` after it fed the target (R-M11-99); none
    /// for a Substitute's hit or a target the action has not shown yet.
    pub hit_hp_before: Vec<Option<u16>>,
    /// `-activate|p|item: Focus Band`: the Pokémon it held, and how many hits had landed before
    /// (the band's hit is the next one; a confusion self-hit or a crash has none).
    pub focus_band_held: Vec<(Who, usize)>,
    /// `-enditem|p|Focus Sash`: the Pokémon whose sash held (a roll that leaves a holder at full
    /// HP on 1 by itself shows the same HP and keeps the sash).
    pub focus_sash_held: Vec<Who>,
    /// `-enditem|p|Focus Sash|[from] move: Knock Off`: a sash the action's Knock Off took — or its
    /// Thief or Covet (R-M11-230). Gen 4's holds silently through the move and is used once it is
    /// over (`AfterMoveSecondary`), which finds it gone: whether it held cannot be seen (R-M11-129).
    pub focus_sash_knocked_off: Vec<Who>,
    /// `-ability|p|Sturdy` (no `[from]`: an OHKO move it stops is `-immune|p|[from] ability:
    /// Sturdy`): the Pokémon Sturdy left on 1 from full HP.
    pub sturdy_held: Vec<Who>,
    /// `-activate|p|move: Endure`: the Pokémon Endure left on 1 (E5c: a roll that leaves it on 1
    /// by itself shows the same HP, not the line).
    pub endure_held: Vec<Who>,
    /// Whose Substitute each such hit struck, and whether it broke. The protocol does not
    /// show a Substitute's HP; the boundary frame does.
    pub substitute_struck: Vec<(Who, bool)>,
    /// A damaging move failed before hitting anything (`-fail|user`: Fake Out after the first
    /// turn, Sucker Punch …): it draws no hit decision.
    pub failed: bool,
    /// The move had nobody to aim at (`[notarget]`): no decision at all, status move or not.
    pub no_target: bool,
    /// `-hitcount` of a multi-hit move: the hits that actually landed.
    pub hit_count: Option<u16>,
    /// Targets the move missed (`-miss|user|target`) and targets it could not affect
    /// (`-immune|target`); a spread move reports these per target.
    pub missed: Vec<Who>,
    pub immune: Vec<Who>,
    /// The targets among `immune` stopped at TryHit (a guard, an absorbing ability, Lightning
    /// Rod) rather than by a type immunity: in Gen 3 these passed the accuracy roll.
    pub try_hit_blocked: Vec<Who>,
    /// The targets among `try_hit_blocked` a guard stopped (`-activate|p|move: Protect`, Max
    /// Guard …): nothing of the target's own showed.
    pub guarded: Vec<Who>,
    /// The targets among `try_hit_blocked` an absorbing ability took (`-ability|p|Storm
    /// Drain|boost`, an absorbing heal, Flash Fire): before any status the move would set.
    pub absorbed: Vec<Who>,
    /// Pokémon dragged in by this action (`drag` events: Roar, Dragon Tail, Red Card), in
    /// order; each names the slot it entered.
    pub dragged_in: Vec<Who>,
    /// Every HP value this action committed, in order: move damage, confusion self-hit, recoil,
    /// drain / self heal. Compared one-to-one with the engine's HP commits for the action.
    pub damages: Vec<(Who, u16)>,
    pub secondary_applied: bool,
    /// The damaged targets a secondary landed on, with what it did (`status:brn`, `boost`,
    /// `unboost`, `start:confusion`, `flinch` …): a spread move rolls per target (Discharge may
    /// paralyse one foe and not the other), and Fire Fang's flinch is not its burn. The count is
    /// how many hits had landed when it showed (a multi-hit move rolls after every hit);
    /// `usize::MAX` for a flinch, which only the victim's later `cant` shows.
    pub secondary_on: Vec<(Who, String, usize)>,
    /// The abilities a move gave Pokémon, in log order (`-ability|p|New|…|[from] move: …`:
    /// Entrainment, Role Play, Simple Beam …).
    pub abilities_set: Vec<(Who, String)>,
    /// The Pokémon the actor's Magician took an item from (`-item|actor|…|[from] ability:
    /// Magician|[of] target`).
    pub magician_from: Option<Who>,
    /// A contact reaction on the actor (`-status … [from] ability: Static|[of] …`).
    pub contact_status: Option<String>,
    /// How many hits had landed when that contact status came (a multi-hit move rolls the
    /// reaction after every hit; only the one after this hit succeeded).
    pub contact_status_after_hits: usize,
    /// Whose ability it was (`[of] p2a: Pinsir`): a spread move reports every hit before the
    /// reactions, so the reaction belongs to the target named here.
    pub contact_status_of: Option<Who>,
    /// Every hit count a contact status came after: a berry that cured the first lets a later
    /// hit's reaction take again (Lum Berry between two Flame Body burns, R-M8-138).
    pub contact_status_hits: Vec<usize>,
    /// Sweet Veil stopped a sleep on the user after its hits (`-block|user|ability: Sweet
    /// Veil`, which it announces whatever put it to sleep): a contact ability's draw that came
    /// to sleep (Effect Spore), with the hits by then (R-M11-15).
    pub contact_sleep_blocked: Vec<usize>,
    /// The move a Disable sealed (`-start|target|Disable|Move`): Gen 1 picks it at random.
    pub disabled_move: Option<String>,
    /// Gen 1: the slot it drew (`debug|Disable: disabling move X in slot N`, the oracle's
    /// `disableslot` event) — two slots may hold the move (a Mimic's copy). Recordings older than
    /// the event leave it to the move's name.
    pub disabled_slot: Option<usize>,
    /// The types a `-start|p|typechange|T` line of this action names (Conversion's draw), by
    /// Pokémon; `[silent]` and ability-caused ones left out.
    pub typechanges: Vec<(Who, String)>,
    /// Each time Cursed Body disabled the actor's move (`-start|user|Disable|…|[from] ability:
    /// Cursed Body|[of] holder`): how many hits had landed, and whose ability it was. A Mental
    /// Herb that cures it lets a later hit's take again.
    pub cursed_body: Vec<(usize, Option<Who>)>,
    /// The holder's Mummy, Lingering Aroma or Wandering Spirit took the actor's ability
    /// (`-activate|holder|ability: Mummy|user|[ability] …`; Wandering Spirit's
    /// `-activate|user|Skill Swap|…|[of] holder`): how many hits had landed. Its own hit
    /// reactions roll no more after (R-M8-86, R-M8-133).
    pub ability_taken_after: Option<usize>,
    /// The ability went by Wandering Spirit's trade (`-activate|user|Skill Swap|…`): the holder
    /// now has the user's, which may react to the later hits itself (Static, R-M9-35).
    pub ability_traded: bool,
    /// Poison Touch / Toxic Chain statused a target (`-status|target|…|[from] ability: Poison
    /// Touch|[of] user`): the target, and how many hits had landed.
    pub dealt_status: Vec<(Who, usize)>,
    /// Cute Charm infatuated the actor (`-start|user|Attract|[from] ability: Cute Charm|[of]
    /// holder`): how many hits had landed, and whose ability it was.
    pub cute_charm: Option<(usize, Option<Who>)>,
    /// Every hit count a Cute Charm infatuation came after (Mental Herb between two, R-M8-138).
    pub cute_charm_hits: Vec<usize>,
    /// Protect / Detect succeeded (`-singleturn`).
    pub protected: bool,
    /// The protection the action's snatcher took went up (its `-singleturn`: a Gen 5 Quick Guard
    /// Snatch took, R-M11-113).
    pub snatcher_protected: bool,
    /// Asleep, the actor used a `sleepUsable` move (Snore, Sleep Talk): its `cant|p|slp` is
    /// part of this action, which goes ahead (DESIGN.md §42.1).
    pub slept_through: bool,
    /// The chain of moves this action called (Showdown's further `move` lines with `[from]
    /// move: …`, DESIGN.md §42.1), outermost first: the engine runs them after the caller's own
    /// effect, so the plan and the fates are the innermost move's. A reflection's called move
    /// has another user than the action's (§42.8).
    pub called: Vec<CalledMove>,
    /// Status the actor shook off at the start of the action (slp / frz).
    pub cured: Option<String>,
    /// The actor's `defrost` move thawed it (`-curestatus … frz|[from] move: …`).
    pub defrosted: bool,
    /// Targets the move's hit thawed (a Fire move; Gen 2 Tri Attack drawing a burn).
    pub thawed: Vec<Who>,
    /// The power a move drew as it started (`-activate|user|move: Magnitude|N`).
    pub magnitude: Option<u16>,
    /// The PP the user's Spite took (`-activate|target|move: Spite|move|N`; Gen 2-3: the draw).
    pub spite_drop: Option<u16>,
    /// A move's own power chance took (`-activate|user|move: Fickle Beam`).
    pub power_chance: bool,
    /// The category a move chose as it started, when it says (`[anim] Shell Side Arm Physical`
    /// on its line, `-hint|Physical Shell Side Arm` once it hits): true for physical.
    pub physical_hint: Option<bool>,
    /// Effects the action applied, as (target, kind): `status:par`, `start:confusion`,
    /// `boost`, `heal`. Status moves report through these, not through damage.
    pub applied: Vec<(Who, String)>,
    /// The user's own effects among `applied`, each with the hits shown before it: a multi-hit
    /// move's self-boost (Parental Bond Fiery Dance) belongs to the hit it follows.
    pub user_applied_hits: Vec<(String, usize)>,
    /// A berry the Pokémon ate drew a decision at the `Update` that fed it: a confusion berry
    /// confused it (`-enditem|p|Figy Berry|[eat]`, its heal, `-start|p|confusion`: the duration),
    /// Starf Berry raised a stat (`-boost|p|spd|2|[from] item: Starf Berry`: the stat). With how
    /// many hits had landed. Not a secondary.
    pub berry_draws: Vec<(Who, usize, BerryDraw)>,
    /// How many of `berry_draws` came before the action's first `drag`: the rest were eaten at
    /// the `Update` after it (a Roar that took the foe's Unnerve away), after the drag's draw.
    pub berry_draws_at_drag: Option<usize>,
    /// The user that took the target's berry and ate it (`-enditem|target|X Berry|[from]
    /// stealeat|[move] Pluck|[of] user`): Pluck's and Bug Bite's `onHit`, so its draw comes before
    /// the hit's `DamagingHit` reactions, not at the `Update` after them (R-M9-48).
    pub stolen_berry: Option<Who>,
    /// The Pokémon that ate the berry this Fling threw at it (`flung`), and the berry: eaten in
    /// the move's `onHit`, so its draws come before the hit's reactions, as a stolen one's
    /// (R-M10-3).
    pub flung_berry: Option<(Who, String)>,
    /// A Pursuit striking a Pokémon as it switches out (`-activate|target|move: Pursuit` right
    /// before its move line): Gen 3-4 run it without BeforeMove.
    pub intercepted: bool,
    /// The user's lock (Thrash and its kind) ended in this action and confused it
    /// (`-start|user|confusion|[fatigue]`; Gen 1's `[silent]`, as the last use starts).
    pub fatigue: bool,
    /// A Dancer dancing along after the action before it (`-activate|dancer|ability: Dancer`,
    /// §42.9): Showdown's `runMove` inside that action, which the engine runs there too — the
    /// replay plans the dance after that action's own move (DESIGN.md R-M8-78).
    pub danced: bool,
    /// An instructed Pokémon's extra use of its move (`-singleturn|p|move: Instruct` right
    /// before it): the instructor's action injects it, so it is no turn action of its user's —
    /// the speed-tie ranking reads that user's own action.
    pub instructed: bool,
    /// The priority chances that went off as Instruct built that use (`resolveAction`'s
    /// `FractionalPriority`: `-activate|p|ability: Quick Draw` or `item: Quick Claw` between the
    /// `-singleturn` and the move, DESIGN.md R-M9-32).
    pub instructed_chances: Vec<PriorityChance>,
    /// A Rage user's rage as the boundary frame shows it (`attribute_frame_rage`): Gen 3's flag
    /// is Rage's accuracy check, which Showdown's `-immune` hides against a Ghost (§15.19).
    pub raging_after: Option<bool>,
    /// Forewarn warning as an ability the action's move handed over starts (Skill Swap, Role
    /// Play, Entrainment, Doodle, Transform — R-M10-46; Wandering Spirit's trade): each `-activate|holder|ability:
    /// Forewarn|<move>|[of] <foe>` line's arguments. Its draw is the action's; an entrant's is
    /// `entrant_ability_tape`'s.
    pub forewarned: Vec<Vec<String>>,
    /// Gen 4-5 Frisk naming an item as an ability the action's move handed over starts (Transform
    /// copying it, R-M11-123): each `-item||<item>|[from] ability: Frisk|[of] <holder>` line's
    /// holder and item. Its draw is the action's; an entrant's is `entrant_ability_tape`'s.
    pub frisked: Vec<(Who, String)>,
    /// The Lightning Rod / Storm Drain holder that drew the action's own move
    /// (`-activate|holder|ability: Storm Drain` right after its `move` line, which names the
    /// holder): the target the move was aimed at first is another (R-M11-7).
    pub redirected_by: Option<Who>,
}

impl ActionOracle {
    pub(in crate::support::scenario) fn new(user: Who) -> Self {
        Self {
            user,
            move_name: None,
            move_target: None,
            own_target: None,
            mimicked: None,
            fail_named_the_move: false,
            cant: None,
            cant_holder: None,
            hit: true,
            crits: Vec::new(),
            substitute_hits: Vec::new(),
            hit_targets: Vec::new(),
            hit_hp: Vec::new(),
            hit_hp_before: Vec::new(),
            snatched_by: None,
            focus_band_held: Vec::new(),
            focus_sash_held: Vec::new(),
            focus_sash_knocked_off: Vec::new(),
            sturdy_held: Vec::new(),
            endure_held: Vec::new(),
            substitute_struck: Vec::new(),
            failed: false,
            no_target: false,
            hit_count: None,
            missed: Vec::new(),
            immune: Vec::new(),
            z_status: false,
            crashed: false,
            fell_after_move: false,
            try_hit_blocked: Vec::new(),
            guarded: Vec::new(),
            absorbed: Vec::new(),
            dragged_in: Vec::new(),
            damages: Vec::new(),
            secondary_applied: false,
            secondary_on: Vec::new(),
            abilities_set: Vec::new(),
            magician_from: None,
            contact_status: None,
            contact_status_after_hits: 0,
            contact_status_of: None,
            contact_status_hits: Vec::new(),
            contact_sleep_blocked: Vec::new(),
            disabled_move: None,
            disabled_slot: None,
            typechanges: Vec::new(),
            cursed_body: Vec::new(),
            ability_taken_after: None,
            ability_traded: false,
            dealt_status: Vec::new(),
            cute_charm: None,
            cute_charm_hits: Vec::new(),
            protected: false,
            snatcher_protected: false,
            slept_through: false,
            called: Vec::new(),
            cured: None,
            defrosted: false,
            thawed: Vec::new(),
            magnitude: None,
            spite_drop: None,
            power_chance: false,
            physical_hint: None,
            applied: Vec::new(),
            user_applied_hits: Vec::new(),
            berry_draws: Vec::new(),
            berry_draws_at_drag: None,
            stolen_berry: None,
            flung_berry: None,
            intercepted: false,
            fatigue: false,
            raging_after: None,
            forewarned: Vec::new(),
            frisked: Vec::new(),
            redirected_by: None,
            danced: false,
            instructed: false,
            instructed_chances: Vec::new(),
        }
    }

    /// The move the action used: the innermost it called, if it called one (Metronome's Jump
    /// Kick crashes as its own, R-M8-61; Metronome's Spite shows its own drop, R-M8-67; its Rest
    /// heals silently, R-M8-70).
    pub(in crate::support::scenario) fn used_move(&self) -> Option<&String> {
        self.called
            .last()
            .map(|called| &called.name)
            .or(self.move_name.as_ref())
    }
}

/// The abilities that stop another Pokémon's move once it started (`onAnyTryMove` /
/// `onFoeTryMove`: `cant|holder|ability: …|move|[of] user`): the move's user does not go ahead.
pub(in crate::support::scenario) const TRY_MOVE_STOPPERS: [&str; 4] = [
    "ability: Damp",
    "ability: Dazzling",
    "ability: Queenly Majesty",
    "ability: Armor Tail",
];

/// A sleeping Pokémon's Snore or Sleep Talk (`sleepUsable`, DESIGN.md §42.1): its `cant|p|slp`
/// opened the very action that goes on with the user's next BeforeMove check or its move —
/// a sleeping Pokémon's other moves stop at the `cant`.
pub(in crate::support::scenario) fn sleeps_through(out: &mut [ActionOracle], user: &Who) {
    if let Some(last) = out.last_mut()
        && last.user == *user
        && last.cant.as_deref() == Some("slp")
        && last.move_name.is_none()
    {
        last.cant = None;
        last.hit = true;
        last.slept_through = true;
    }
}

/// Whether a thaw starts the thawed Pokémon's own action: its own thaw is the first of its
/// BeforeMove's checks, so the events after it, up to its `move` or `cant` — or its confusion
/// striking, which ends the action in a self-hit — are all its own (a confusion wearing off, an
/// attraction, Struggle's `-activate`). Anything about another Pokémon, a switch, the turn's end
/// comes after a hit's thaw instead (R-M9-52).
pub(in crate::support::scenario) fn own_action_follows(rest: &[Value], thawed: &Who) -> bool {
    let is =
        |value: &Value| serde_json::from_value::<Who>(value.clone()).ok().as_ref() == Some(thawed);
    for event in rest {
        match event["kind"].as_str().unwrap_or("") {
            "move" => return is(&event["user"]),
            "cant" => return is(&event["pokemon"]),
            // Confusion striking: the action ends in the self-hit, with no `move` or `cant`.
            "activate" if event["args"][1] == "confusion" => {
                return who_from_text(&event["args"][0]).as_ref() == Some(thawed);
            }
            "turn" | "upkeep" | "residual" | "switch" | "drag" => return false,
            // A note to the reader names no one: Wonder Room's on the Body Press the thawed
            // Pokémon is about to use (R-M11-183).
            "hint" => {}
            _ => {
                let about_it = is(&event["pokemon"])
                    || who_from_text(&event["args"][0]).as_ref() == Some(thawed);
                if !about_it {
                    return false;
                }
            }
        }
    }
    false
}
