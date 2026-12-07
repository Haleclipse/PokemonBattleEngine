//! Showdown's messages against the events' (DESIGN.md §48.4.5, E5): at each checkpoint, the
//! boundary's lines of the kinds compared against the records the engines rendered since the last
//! checkpoint, kind by kind and Pokémon by Pokémon.
//!
//! - E5a, the hit messages: `-miss`, `-crit`, `-supereffective`, `-resisted`, `-hitcount`.
//! - E5b, the other moves' notices: Snatch's, After You's, Quash's, Dancer's, Lightning Rod's and
//!   Storm Drain's `-activate`, Instruct's `-singleturn`, a Pledge's `-waiting` and `-combine`.
//! - E5c, a Substitute taking a hit: `-activate|p|Substitute|[damage]` (`move: Substitute` from
//!   Gen 6); Endure's, Focus Band's and Sturdy's hold on 1 HP; confusion's and infatuation's
//!   `-activate` as their holder comes to move; `-ohko`; Perish Song's `-start|p|perishN`;
//!   Gravity's `-activate` on each Pokémon it brings down.
//! - E5d, the other `-activate`s of an event the engine had: Protect's (Max Guard's) block, Bide
//!   storing, `trapped`, a partial trap starting (not in Gen 1, whose binding says nothing),
//!   Skill Swap, Mimic's copy (`-start|p|Mimic|move` in Gen 1 and from Gen 5) and Sketch's (Gen
//!   2-4 write Mimic's line), Quick Claw, Spite, Lock-On and Mind Reader (counted, not named).
//! - E5e, the other `-activate`s of an event shown: the guards' blocks, the PP and items, a drag
//!   held, Court Change, the abilities shown as they act (`ACTIVATED_ABILITIES`).
//! - E5f, the side conditions': Sticky Web catching an entrant, Mist refusing a `boost()`'s drops
//!   (once, none for a secondary effect), Safeguard refusing a status, confusion or Yawn.
//! - E5g, the notices that had no trace: Pursuit, Destiny Bond, Gen 2's Rage building; the moves'
//!   own (`MoveActivated`: Beat Up, Trick, Heal Bell, Haze, the splits …; Magnitude's number);
//!   Feint's and the `[broken]` protections lifted; Misty and Electric Terrain's refusals;
//!   Poltergeist reading the item. Not compared: Celebrate's and Struggle's lines (their move
//!   lines say it all), and Own Tempo's, Insomnia's, Vital Spirit's and Gooey's (their `-immune`,
//!   `-fail` and `-ability` show the ability too: with the `-fail` / `-immune` comparison).
//!
//! - E5h, the refusals, first batch: every `cant` by its reason (Damp's and its kin's naming the
//!   holder; Shell Trap's an unsprung failure; Heal Block's on Pollen Puff, Showdown's FIXME, the
//!   target's refusal of its heal), `-prepare`, Gen 1-4's `-notarget`, `-immune|p|[ohko]` and
//!   `[from] ability: X` for `IMMUNE_ABILITIES`, `-block` for Ability Shield, Dynamax and Pastel
//!   Veil, a strong weather's `-fail`.
//! - E5h, second batch: the bare `-immune` (a type's, a move's own `onTryImmunity`, a status its
//!   effect carries, a drop a Substitute keeps out, Rototiller's airborne, Telekinesis's
//!   unliftable, Gen 7 Pollen Puff's ally), the absorbing abilities' where they took nothing,
//!   `-fail|target|st` and Uproar's, `-fail|target|unboost` once for a `boost()`.
//! - E5h, the bare `-fail` (R-M11-294), by whom `MoveFailed` names (`named`: the user, the target
//!   in Gen 1-2's `moveHit`, the target a move's own line names) and only where it is said
//!   (`shown`: not after a refusal's own line, Showdown's `null`); a heal at full HP
//!   (`-fail|p|heal`); a move's own `-fail|…|move: X` (a Substitute that cannot be made, Sky
//!   Drop's heavy target …), a weight move's at a Dynamax target, a strong weather keeping a
//!   weather move's off. Not compared: Showdown's after a Gen 2 Splash and its gen2 Substitute's
//!   `[block] Sketch` (the cartridge's "But nothing happened!", issues.md I243).
//! - E5h, third batch (R-M11-297): the typed refusals — `VolatileBlocked` (Own Tempo's confusion,
//!   Insomnia and its kin against Yawn, the veils' `-block`), Rest's user's Insomnia, Heal Bell's
//!   and Aromatherapy's allies and Soundproof's side refusal as `HitBlocked` — and Corrosive Gas's,
//!   Ally Switch's and Teatime's own `-fail`. Every `-immune` and `-block` line is compared; Own
//!   Tempo's, Insomnia's, Vital Spirit's, Gooey's and Tangling Hair's own lines too.
//!
//! `MESSAGES_DEBUG=1` prints each checkpoint's events, both engines'.

mod compare;
mod kinds;

pub(in crate::support::scenario) use compare::compare_messages;
