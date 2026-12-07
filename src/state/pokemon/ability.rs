//! A Pokémon's ability state.

use serde::{Deserialize, Serialize};

use crate::ids::{ItemId, MoveId};

use super::stats::KeptRaises;

/// Showdown `abilityState`: what the Pokémon's ability keeps between events. Entering the field
/// starts it over (`switchIn`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AbilityState {
    /// Gorilla Tactics: the move it locked the Pokémon into (`choiceLock`).
    #[serde(with = "crate::snapshot::wire")]
    pub choice_lock: Option<MoveId>,
    /// Trace: still looking for an ability to copy (`seek`); every `Update` looks again.
    pub trace_seek: bool,
    /// Gen 9 Protean / Libero changed the holder's type this stint (`abilityState.protean`).
    pub protean_used: bool,
    /// Supreme Overlord: the side's fainted Pokémon when it came in, at most 5 (`fallen`).
    pub fallen: u8,
    /// Slow Start: the turn ends left before it wears off (`counter`); 0 once over.
    pub slow_start: u8,
    /// Unnerve, As One: started since the Pokémon came in (`unnerved`); while it is, foes eat
    /// no berries.
    pub unnerved: bool,
    /// Berserk, Anger Shell: a move that strikes once has hurt the Pokémon and its
    /// `AfterMoveSecondary` has not come yet (`!checkedBerserk`, `!checkedAngerShell`); until
    /// it does, the Pokémon eats no healing berry.
    pub hp_berries_wait: bool,
    /// Neutralizing Gas: its `End` has run (`ending`) — it suppresses nothing more until the
    /// holder comes in again.
    pub ending: bool,
    /// Gluttony: a Neutralizing Gas ending started it again and took its flag down
    /// (`abilityState.gluttony = false`): its pinch berries wait for a quarter of the HP until the
    /// holder takes damage (`onDamage` sets the flag) or the ability starts anew (R-M11-41).
    pub gluttony_waits: bool,
    /// Cud Chew: the berry the Pokémon ate and the turn ends left before it eats it again
    /// (`berry`, `counter`).
    #[serde(with = "crate::snapshot::wire")]
    pub cud_chew: Option<(ItemId, u8)>,
    /// Ripen: the berry the Pokémon last ate was a resist berry (`berryWeaken`); the next hit
    /// it takes is halved again, which uses the note up.
    pub berry_weaken: bool,
    /// Disguise / Ice Face (Showdown `effectState.busted`): a move has broken the forme that
    /// takes hits whole, and the `Update` has not put it back (DESIGN.md §43.4).
    pub busted: bool,
    /// Embody Aspect (Showdown `abilityState.embodied`, DESIGN.md §44.6): the Ogerpon `-Tera`
    /// forme has raised its stat this stint on the field — the entry resets the ability state
    /// (`switchIn`'s `initEffectState`), so coming back raises it again.
    pub embodied: bool,
    /// Opportunist: the raises its foes got since it last copied them (`boosts`).
    pub opportunist: KeptRaises,
    /// Showdown `abilityState.effectOrder`: when this state was started, in the battle's order
    /// (`BattleState::restart_ability_state`). Handlers of equal speed in a fast-exit event
    /// (`compareRedirectOrder`: Lightning Rod, Follow Me) run the earlier-started first.
    pub effect_order: u32,
}
