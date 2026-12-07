//! The Move Shell (DESIGN.md §15): every move, ordinary or custom, runs the same sequence. One
//! file per stage:
//!
//! | file | stage |
//! |---|---|
//! | `shell` | the sequence itself (BeforeMove, PP, targeting, TryMove, the per-target loop), the move result (§22.8) |
//! | `targeting` | execution-time retargeting and redirection (§15.4) |
//! | `hit_gate` | semi-invulnerability, type immunity, TryHit, Substitute, one-hit KO immunity, accuracy |
//! | `primary` | declarative status primaries (§15.2) |
//! | `hit_sequence` | the damage primary's hits, contact reactions, recoil (§15.3) |
//! | `hit_reactions` | the chance reactions after the ordered ones: Effect Spore, Cursed Body, Poison Touch (§21) |
//! | `damage_calc` | one hit's damage: critical hit, fixed damage, the damage formulas (§19, §22.6) |
//! | `future_attack` | Future Sight / Doom Desire: the use foresees, the residual strikes (§15.22) |
//! | `base_power` | the BasePower stage (§22.5, §22.7) |
//! | `secondary` | secondary effects (§21) |
//! | `after_move` | self-switch, damaging phazing, item reactions, the user's item (§30) |

mod action_effects;
mod after_move;
mod attack_record;
mod base_power;
mod bide;
mod binding;
mod call_frame;
mod cartridge_damage;
mod damage_calc;
mod future_attack;
mod hit_gate;
mod hit_reactions;
mod hit_sequence;
mod metronome;
mod outcome;
mod pipeline;
mod primary;
mod rage;
mod rampage;
mod secondary;
mod shell;
mod targeting;
mod thaw;
mod uproar;

pub(crate) use action_effects::ActionEffects;
pub(crate) use call_frame::CallFrame;
pub(in crate::engine) use call_frame::MAX_CALL_DEPTH;
pub use future_attack::future_strike;
pub(crate) use hit_gate::chart_effectiveness;
pub use hit_gate::type_immunity;
pub use outcome::{HitOutcome, MoveExecution, ZMoveExecution};
pub(in crate::engine) use pipeline::ArmedFocusItem;
pub(crate) use pipeline::MovePipeline;
pub use targeting::{
    curse_redirect_candidates, deciding_redirector, random_retarget_candidates,
    redirector_cancels_smart_target, smart_targets,
};
