//! A rule table's ruling on a thing (Showdown `RuleTable.check`, `getReason`) and what a set has
//! as the bans name it (`setHas`).

use std::collections::BTreeSet;

use crate::format::table::RuleTable;

/// What a set has, as the bans name it (`pokemon:…`, `item:…`, `pokemontag:…`): Showdown's
/// `setHas`, read by the combination bans and the team's clauses.
pub type SetHas = BTreeSet<String>;

/// Showdown `RuleTable.check`: a thing whitelisted (`''`), banned (the reason), or neither
/// (`null`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allowed,
    Banned(String),
    Neutral,
}

impl RuleTable {
    /// Showdown `check(thing, setHas)`: an unban first; then, the set marked as having the
    /// thing, its ban's reason.
    pub fn check(&self, thing: &str, set_has: Option<&mut SetHas>) -> Verdict {
        if self.has(&format!("+{thing}")) {
            return Verdict::Allowed;
        }
        if let Some(set_has) = set_has {
            set_has.insert(thing.to_string());
        }
        match self.reason(&format!("-{thing}")) {
            Some(reason) => Verdict::Banned(reason),
            None => Verdict::Neutral,
        }
    }

    /// Showdown `getReason`: `banned by <rule>`, `banned`, or for Nonexistent `not obtainable`.
    /// (Showdown also tests `key.startsWith('obtainable')`, which a `-` key never does.)
    pub fn reason(&self, key: &str) -> Option<String> {
        let source = self.entries.get(key)?;
        Some(if key == "-nonexistent" || key.starts_with("obtainable") {
            "not obtainable".into()
        } else if source.is_empty() {
            "banned".into()
        } else {
            format!("banned by {source}")
        })
    }
}
