//! The special mechanics a format allows and the engine supports.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpecialMechanics {
    pub mega: bool,
    pub z_move: bool,
    pub dynamax: bool,
    pub tera: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct EngineMechanicSupport {
    pub(super) mega: bool,
    pub(super) z_move: bool,
    pub(super) dynamax: bool,
    pub(super) tera: bool,
}

pub(super) const ENGINE_MECHANIC_SUPPORT: EngineMechanicSupport = EngineMechanicSupport {
    // Mega Evolution and Ultra Burst are implemented (DESIGN.md §44.3, R-O.9): the stone's
    // forme change, the `-mega` / `-burst` records and the Gen 7 re-queue.
    mega: true,
    // Z-Moves are implemented (DESIGN.md §44.4, R-O.4): the crystal converts the chosen move and
    // the Z-Move runs in its place.
    z_move: true,
    // Terastallization is implemented (DESIGN.md §44.6, R-O.2): the choice changes the types and
    // STAB, and it runs as its own queue step.
    tera: true,
    // Dynamax is implemented (DESIGN.md §44.5, R-O.6): the HP doubles and every move runs as its
    // Max Move.
    dynamax: true,
};
