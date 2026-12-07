//! `BehaviorComponent`: which Showdown callbacks a behavior field stands for, and the checks
//! over them.

/// One component of an effect's behavior and the Showdown callbacks it stands for (DESIGN.md
/// §25.1). Moves, abilities and items each keep a table of these next to their behavior struct,
/// and the same table drives both sides of the registry: the dex's support classification
/// (every callback a generation declares must be covered) and the per-generation behavior the
/// engine runs (a component is active only where the generation declares one of its
/// callbacks: Gen 2's Growth has no `onModifyMove`, Gen 2's Dragon Fang declares nothing).
pub(crate) struct BehaviorComponent<B> {
    /// The Showdown callbacks this component stands for (upstream terms, data only).
    pub source_callbacks: fn(&B) -> &'static [&'static str],
    /// Switches the component off in `behavior`.
    pub disable: fn(&mut B),
}

/// Every Showdown callback some component of `behavior` stands for.
pub(crate) fn covered_callbacks<B>(
    components: &[BehaviorComponent<B>],
    behavior: &B,
) -> Vec<&'static str> {
    let mut covered = Vec::new();
    for component in components {
        for callback in (component.source_callbacks)(behavior) {
            if !covered.contains(callback) {
                covered.push(*callback);
            }
        }
    }
    covered
}

/// `behavior` without the components none of whose callbacks `declared` lists. A component that
/// stands for no callback (Showdown hard-codes it: Facade's exemption from the burn drop) is
/// kept.
pub(crate) fn restricted_to<B>(
    components: &[BehaviorComponent<B>],
    mut behavior: B,
    declared: &[String],
) -> B {
    for component in components {
        let callbacks = (component.source_callbacks)(&behavior);
        if !callbacks.is_empty()
            && !callbacks
                .iter()
                .any(|callback| declared.iter().any(|d| d == callback))
        {
            (component.disable)(&mut behavior);
        }
    }
    behavior
}
