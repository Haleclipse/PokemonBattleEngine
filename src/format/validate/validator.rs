//! `TeamValidator`: a format's validator, built from the library, and the dex lookups the rulings
//! share (`dex.species.get`, `dex.items.get`, `dex.abilities.get`).

use std::borrow::Cow;

use crate::format::data::{FormatData, FormatEntry};
use crate::format::learnset::{Learnsets, PokemonGoTable};
use crate::format::legality::{Aliases, LegalityData, Named, SpeciesFacts, ThingFacts};
use crate::format::library::{BASE_MOD, FormatLibrary};
use crate::format::resolve::{FormatError, FormatResolver};
use crate::format::table::RuleTable;

/// A format's team validator.
#[derive(Clone)]
pub struct TeamValidator<'d> {
    pub format: &'d FormatEntry,
    pub library: &'d FormatLibrary,
    /// The learnsets; none on the learnset seam's empty side (`without_learnsets`).
    pub learnsets: Option<Learnsets<'d>>,
    /// Pokémon GO's data; none on the seam's empty side.
    pub pokemon_go: Option<&'d PokemonGoTable>,
    /// The rules as the format's mod defines them.
    pub formats: &'d FormatData,
    pub mod_name: &'d str,
    pub table: RuleTable,
    pub legality: &'d LegalityData,
    pub aliases: &'d Aliases,
    pub generation: u32,
}

/// Nothing (`dex.items.get('')`): no item, no ability, no nature.
pub(super) fn nothing() -> ThingFacts {
    ThingFacts::default()
}

/// The species Showdown makes of a name that is none.
fn missing_species(id: String) -> SpeciesFacts {
    SpeciesFacts {
        name: id.clone(),
        base_species: id.clone(),
        id,
        exists: false,
        tier: Some("Illegal".into()),
        doubles_tier: Some("Illegal".into()),
        nat_dex_tier: Some("Illegal".into()),
        nonstandard: Some("Custom".into()),
        ..SpeciesFacts::default()
    }
}

/// A thing of the data, or the one Showdown makes of a name that is none (named by its id).
pub(super) fn thing(named: Named<'_, ThingFacts>) -> Cow<'_, ThingFacts> {
    match named {
        Named::Found(thing) => Cow::Borrowed(thing),
        Named::Empty => Cow::Owned(ThingFacts::default()),
        Named::Missing(id) => Cow::Owned(ThingFacts {
            key: id.clone(),
            name: id.clone(),
            id,
            ..ThingFacts::default()
        }),
    }
}

impl<'d> TeamValidator<'d> {
    /// A format's validator, with its learnsets: move legality needs them (they are optional
    /// data, DESIGN.md §46).
    pub fn new(library: &'d FormatLibrary, format_id: &str) -> Result<Self, FormatError> {
        Self::with_custom(library, format_id, &[])
    }

    /// A format with custom rules added (`format@@@rule, rule`).
    pub fn with_custom(
        library: &'d FormatLibrary,
        format_id: &str,
        custom_rules: &[String],
    ) -> Result<Self, FormatError> {
        let mut validator = Self::build(library, format_id, custom_rules)?;
        validator.learnsets = Some(
            library
                .learnsets(validator.mod_name)
                .map_err(FormatError::Data)?,
        );
        validator.pokemon_go = Some(library.pokemon_go().map_err(FormatError::Data)?);
        Ok(validator)
    }

    /// The learnset seam's empty side (§45.3): every move learnable, no species event-only, no
    /// Gen 1 encounter — the validator without the learnsets.
    pub fn without_learnsets(
        library: &'d FormatLibrary,
        format_id: &str,
        custom_rules: &[String],
    ) -> Result<Self, FormatError> {
        Self::build(library, format_id, custom_rules)
    }

    fn build(
        library: &'d FormatLibrary,
        format_id: &str,
        custom_rules: &[String],
    ) -> Result<Self, FormatError> {
        let format = library
            .formats()
            .format(format_id)
            .ok_or_else(|| FormatError::UnknownFormat(format_id.to_string()))?;
        let table = FormatResolver::new(library).resolve_custom(format_id, custom_rules)?;
        let legality = library
            .legality(format.mod_name.as_deref().unwrap_or(BASE_MOD))
            .map_err(FormatError::Data)?;
        let aliases = library.aliases().map_err(FormatError::Data)?;
        Ok(Self {
            format,
            library,
            learnsets: None,
            pokemon_go: None,
            formats: library.formats(),
            mod_name: format.mod_name.as_deref().unwrap_or(BASE_MOD),
            table,
            legality,
            aliases,
            generation: u32::from(format.generation.unwrap_or(9)),
        })
    }

    /// Whether the moves are checked against the learnsets: false on the seam's empty side
    /// (`without_learnsets`), whose verdicts can never say a team is legal, only that nothing
    /// else is wrong with it (DESIGN.md §45.6).
    pub fn checks_learnsets(&self) -> bool {
        self.learnsets.is_some()
    }

    /// Another generation's legality data (`dex.forGen(n)`).
    pub fn legality_of(&self, generation: u32) -> Option<&'d LegalityData> {
        self.library.legality(&format!("gen{generation}")).ok()
    }

    /// Whether the rule has the hook in the format's mod (and is in the table).
    pub fn runs(&self, rule: &str, hook: &str) -> bool {
        self.table.has(rule)
            && self
                .formats
                .entry(self.mod_name, rule)
                .is_some_and(|entry| entry.hooks.iter().any(|h| h == hook))
    }

    /// Showdown `dex.species.get(name)`: a species of the data, or the one Showdown makes of a
    /// name that is none (`exists: false`, Illegal, Custom).
    pub fn species(&self, name: &str) -> Cow<'d, SpeciesFacts> {
        match self.legality.species_named(self.aliases, name) {
            Named::Found(species) => Cow::Borrowed(species),
            Named::Empty => Cow::Owned(missing_species(String::new())),
            Named::Missing(id) => Cow::Owned(missing_species(id)),
        }
    }

    /// Showdown `dex.items.get(name)` (a missing one named by its id).
    pub fn item(&self, name: &str) -> Cow<'d, ThingFacts> {
        thing(self.legality.item_named(self.aliases, name))
    }

    /// Showdown `dex.abilities.get(name)`.
    pub fn ability(&self, name: &str) -> Cow<'d, ThingFacts> {
        thing(self.legality.ability_named(self.aliases, name))
    }
}
