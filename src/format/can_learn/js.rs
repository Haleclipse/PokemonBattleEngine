//! The JavaScript string and number readings the port keeps (`parseInt`, `charAt`).

/// `parseInt(text)` of a source's level or event index: the leading digits.
pub(super) fn leading_number(text: &str) -> u32 {
    text.chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap_or(0)
}

pub(super) fn char_at(text: &str, index: usize) -> char {
    text.chars().nth(index).unwrap_or('\0')
}

/// `parseInt(source.charAt(0))` as a number that can be NaN (a source that begins with no digit),
/// so comparisons with it are false as in JavaScript.
pub(super) fn source_gen_f64(source: &str) -> f64 {
    char_at(source, 0).to_digit(10).map_or(f64::NAN, f64::from)
}
