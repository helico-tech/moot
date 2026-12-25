//! What people type, cleaned and checked: contract.md, section 1, "Text and limits". What is wrong is said in the words of
//! ui.md, section 8.

use moot_api::ApiError;

use crate::auth::MIN_PASSWORD;
use crate::ops::invalid;

const MAX_NAME: usize = 80;
const MAX_HANDLE: usize = 32;
const MAX_PASSWORD: usize = 200;

fn too_long(max: usize) -> ApiError {
    invalid(format!("Use at most {max} characters."))
}

/// One line: no control or invisible characters, single spaces, none at the ends.
fn line(text: &str) -> String {
    let hidden = |c: char| {
        c.is_control() || matches!(c, '\u{200b}' | '\u{feff}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    // White space first: a tab and a line break are control characters too.
    let shown: String = text.chars().filter(|c| c.is_whitespace() || !hidden(*c)).collect();
    shown.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The name of a person, a bot or the workspace.
pub fn name(text: &str) -> Result<String, ApiError> {
    let name = line(text);
    match name.chars().count() {
        0 => Err(invalid("Enter a name.")),
        1..=MAX_NAME => Ok(name),
        _ => Err(too_long(MAX_NAME)),
    }
}

/// `@Mia` and `mia` are the same one.
pub fn handle(text: &str) -> Result<String, ApiError> {
    let handle = text.trim().to_lowercase();
    let handle = handle.strip_prefix('@').unwrap_or(&handle);
    if handle.is_empty() {
        return Err(invalid("Enter a handle."));
    }
    let inside = |b: u8| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-');
    if !handle.bytes().all(inside) {
        return Err(invalid("Use letters, numbers, dots, dashes and underscores."));
    }
    if handle.len() > MAX_HANDLE {
        return Err(too_long(MAX_HANDLE));
    }
    if !handle.starts_with(|c: char| c.is_ascii_lowercase()) || !handle.ends_with(|c: char| c.is_ascii_alphanumeric()) {
        return Err(invalid("Start with a letter, and end with a letter or a number."));
    }
    // Words that mean everybody when they stand behind an `@`.
    if ["channel", "here", "everyone", "all"].contains(&handle) {
        return Err(invalid("That handle is taken."));
    }
    Ok(handle.into())
}

/// A password that somebody chooses. It is taken exactly as it is typed.
pub fn new_password(text: &str) -> Result<(), ApiError> {
    if text.chars().count() < MIN_PASSWORD as usize {
        return Err(invalid(format!("Use at least {MIN_PASSWORD} characters.")));
    }
    typed_password(text)
}

/// A password that somebody signs in with. One that is too short is simply wrong.
pub fn typed_password(text: &str) -> Result<(), ApiError> {
    if text.chars().count() > MAX_PASSWORD { Err(too_long(MAX_PASSWORD)) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_what_one_sees() {
        for (typed, line) in [
            ("  Mia \t\r\n Larsen ", "Mia Larsen"),
            ("Mi\u{0}a\u{7f}\u{9b} \u{200b} L\u{202e}ars\u{2066}en\u{feff}", "Mia Larsen"),
            ("田中\u{3000}愛子 👩‍🔧", "田中 愛子 👩‍🔧"),
            ("\u{202d}\u{200b} \u{2069}", ""),
        ] {
            assert_eq!(super::line(typed), line);
        }
    }

    #[test]
    fn a_handle_has_one_form() {
        let of = |typed: &str| handle(typed).map_err(|e| e.message);
        for (typed, handle) in
            [("mia", "mia"), (" @Mia.L-2_x ", "mia.l-2_x"), ("a", "a"), (&"a".repeat(32), &"a".repeat(32))]
        {
            assert_eq!(of(typed), Ok(handle.to_string()));
        }
        for (typed, why) in [
            (" ", "Enter a handle."),
            ("@", "Enter a handle."),
            ("@@mia", "Use letters, numbers, dots, dashes and underscores."),
            ("mia l", "Use letters, numbers, dots, dashes and underscores."),
            ("lucía", "Use letters, numbers, dots, dashes and underscores."),
            (&"a".repeat(33), "Use at most 32 characters."),
            ("2mia", "Start with a letter, and end with a letter or a number."),
            ("mia-", "Start with a letter, and end with a letter or a number."),
            ("Everyone", "That handle is taken."),
        ] {
            assert_eq!(of(typed), Err(why.to_string()), "{typed}");
        }
    }
}
