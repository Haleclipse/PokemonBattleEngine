//! The hit sequence of a damaging move (DESIGN.md §15.3, ROADMAP §6.4 / §6.5): hit count,
//! per-hit damage, Substitute routing, per-hit secondaries and contact reactions, drain and
//! recoil. Split out of `move_pipeline/mod.rs`; every method here is still `MovePipeline`'s.

mod damage;
mod drain_recoil;
mod focus_items;
mod hit_effects;
mod spread;
