use crate::dex::MoveCategory;
use crate::engine::OffensiveStatContext;

/// Huge Power / Pure Power: `chainModify(2)` on physical moves.
pub fn modify_offense(ctx: &mut OffensiveStatContext<'_>) -> Option<u32> {
    (ctx.move_category() == MoveCategory::Physical).then_some(8192)
}

/// Hustle's Attack: `this.modify(atk, 1.5)` on the stat rather than a `chainModify`
/// (`offense_on_stat`): beside a Choice Band the Attack is rounded twice, 145 → 217 → 325, not
/// once at ×2.25 (326, R-M10-65).
pub(super) fn hustle_offense(ctx: &mut OffensiveStatContext<'_>) -> Option<u32> {
    (ctx.move_category() == crate::dex::MoveCategory::Physical).then_some(6144)
}
