//! The critical-hit check (DESIGN.md §22.6).

use crate::dex::ResolvedMove;
use crate::engine::damage::CriticalHit;
use crate::engine::move_pipeline::pipeline::MovePipeline;
use crate::engine::trace::TraceEvent;
use crate::ids::PokemonId;
use crate::rules::Fraction;
use crate::state::RandomRequestKind;

impl<'a> MovePipeline<'a> {
    /// The critical-hit check (DESIGN.md §22.6): `engine::critical_roll` decides whether and
    /// how it is rolled; a target whose ability blocks critical hits (Battle Armor) turns a
    /// landed one back, after the roll (Showdown `CriticalHit` event).
    pub(in crate::engine::move_pipeline) fn roll_critical(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> CriticalHit {
        let roll =
            crate::engine::critical_roll(self.state, self.rules, self.dex, actor, target, move_def);
        let (chance, landed) = match roll {
            crate::engine::CriticalRoll::Never => (Fraction::ZERO, false),
            crate::engine::CriticalRoll::Always => (Fraction::ONE, true),
            crate::engine::CriticalRoll::Chance(numerator, denominator) => (
                Fraction::new(numerator, denominator),
                self.state
                    .rng
                    .roll_ratio_for(RandomRequestKind::Critical, numerator, denominator),
            ),
        };
        // Lucky Chant on the target's side turns it back the same way. Disguise and Ice Face
        // (`onCriticalHit`) turn it back while the forme that takes hits whole is unbroken — Ice
        // Face against a physical move only (`move.category !== 'Physical'`), neither for a move
        // that strikes a Substitute in front of it (R-M10-78).
        let blocked = self.state.pokemon(target).is_some_and(|t| {
            let handlers = crate::engine::ability_handlers(self.state, self.rules, t);
            handlers.blocks_critical_hit
                || handlers.absorbing.is_some_and(|absorbing| {
                    absorbing.answers_before_the_hit(self.state, self.rules, target, move_def)
                })
        }) || crate::engine::protections::lucky_chant(self.state, target);
        let critical = CriticalHit(landed && !blocked);
        self.trace.push(TraceEvent::CriticalChecked {
            actor,
            target,
            move_id: move_def.id,
            chance,
            critical: critical.0,
        });
        critical
    }
}
