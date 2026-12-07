//! The Move Shell (DESIGN.md §15): the one sequence every move runs — BeforeMove, PP, targeting,
//! TryMove, the per-target loop through the hit gate and the primary effect, the once-per-move
//! secondaries and the after-move steps — and the move result it leaves (§22.8).

mod call;
mod commit;
mod execute;
mod finish;
mod hit_batch;
mod on_try;
mod prepare_hit;
mod run;
mod start;
mod targets;
mod try_move;
