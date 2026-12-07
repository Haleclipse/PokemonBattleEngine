//! Showdown ids from names (`to_id`).

/// Showdown's `toID`: lowercase alphanumerics only. Every name lookup goes through it so
/// "Power-Up Punch", "powerUpPunch" and "Power Up Punch" resolve identically.
pub fn to_id(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// `f` of `to_id(name)`, the id built on the stack: a lookup by name (a battle's build asks
/// one per species, ability, item and move) allocates nothing. A name of more than 64
/// alphanumerics — none is — takes `to_id`.
pub fn with_id<R>(name: &str, f: impl FnOnce(&str) -> R) -> R {
    let mut id = [0u8; 64];
    let mut len = 0;
    for byte in name.bytes().filter(u8::is_ascii_alphanumeric) {
        let Some(place) = id.get_mut(len) else {
            return f(&to_id(name));
        };
        *place = byte.to_ascii_lowercase();
        len += 1;
    }
    f(std::str::from_utf8(&id[..len]).expect("ASCII alphanumerics"))
}
