//! What people type, cleaned and checked: contract.md, section 1, "Text and limits". What is wrong is said in the words of
//! ui.md, section 8.

use moot_api::ApiError;

use crate::ops::invalid;

const MAX_NAME: usize = 80;
const MAX_QUOTED: usize = 80;
const MAX_HANDLE: usize = 32;
const MAX_TOPIC: usize = 300;
const MAX_STATUS: usize = 80;
pub const MAX_MESSAGE: usize = 8_000;
const MAX_FILE: usize = 200;
const MAX_QUERY: usize = 200;
const MAX_NONCE: usize = 64;
const MAX_EMOJI: usize = 32; // bytes

fn too_long(max: usize) -> ApiError {
    invalid(format!("Use at most {max} characters."))
}

/// One line: no control or invisible characters, single spaces, none at the ends.
pub fn line(text: &str) -> String {
    let hidden = |c: char| {
        c.is_control() || matches!(c, '\u{200b}' | '\u{feff}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    // White space first: a tab and a line break are control characters too.
    let shown: String = text.chars().filter(|c| c.is_whitespace() || !hidden(*c)).collect();
    shown.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What others wrote or chose, in a line of the server: between quotes, on one line, at most 80 characters. Nothing in it ends the quote or
/// turns the text around, so it never sounds like the server. The only place that does this: contract.md, section 1, "Asking first".
pub fn quoted(text: &str) -> String {
    let marks = |c: char| {
        matches!(c, '“' | '”' | '„' | '‟' | '"' | '＂' | '″' | '‶' | '〝' | '〞' | '〟')
            || matches!(c, '❝' | '❞' | '❠' | 'ʺ' | 'ˮ')
    };
    // Marks of a direction and other signs that nobody sees, beside those of `line`.
    let hidden = |c: char| {
        matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}')
            || matches!(c, '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
            || matches!(c, '\u{34f}' | '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}')
    };
    let plain: String = line(text).chars().filter(|c| !hidden(*c)).map(|c| if marks(c) { '\'' } else { c }).collect();
    let mut shown: String = plain.chars().take(MAX_QUOTED).collect();
    if shown.len() < plain.len() {
        shown.pop();
        shown = format!("{}…", shown.trim_end());
    }
    format!("“{shown}”")
}

/// What a browser is, from what it says of itself: `Safari on iPhone`. As `device.ts` of the web app has it, but for an iPad that says that
/// it is a Mac: only the browser itself knows.
pub fn device(agent: &str) -> String {
    const SYSTEMS: [(&str, &str); 7] = [
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android"),
        ("Mac", "Mac"),
        ("Windows", "Windows"),
        ("CrOS", "Chromebook"),
        ("Linux", "Linux"),
    ];
    // Most of them also say that they are Chrome, and nearly all that they are Safari.
    const BROWSERS: [(&str, &str); 7] = [
        ("Edg", "Edge"),
        ("OPR", "Opera"),
        ("Firefox", "Firefox"),
        ("FxiOS", "Firefox"),
        ("Chrome", "Chrome"),
        ("CriOS", "Chrome"),
        ("Safari", "Safari"),
    ];
    let first = |all: &[(&str, &'static str)]| all.iter().find(|(mark, _)| agent.contains(mark)).map(|(_, name)| *name);
    let browser = first(&BROWSERS).unwrap_or("Browser");
    first(&SYSTEMS).map_or(browser.into(), |system| format!("{browser} on {system}"))
}

/// What somebody writes, with its lines. Spaces at the start of the first line stay: they can be code.
fn block(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let shown: String = text.chars().filter(|c| matches!(c, '\n' | '\t') || !c.is_control()).collect();
    let shown = shown.trim_end();
    let first = shown.find(|c: char| !c.is_whitespace()).unwrap_or(0);
    let start = shown[..first].rfind('\n').map_or(0, |line| line + 1);
    shown[start..].into()
}

/// The text of a message. It may be empty: only a message without files needs one.
pub fn message(text: &str) -> Result<String, ApiError> {
    let text = block(text);
    if text.chars().count() > MAX_MESSAGE { Err(too_long(MAX_MESSAGE)) } else { Ok(text) }
}

/// What somebody searches for. What is in it is read by `store::fts_query`.
pub fn query(text: &str) -> Result<(), ApiError> {
    if text.chars().count() > MAX_QUERY { Err(too_long(MAX_QUERY)) } else { Ok(()) }
}

/// What somebody calls a file, without the folder that it was in. It is never refused, and never a path.
pub fn file_name(text: &str) -> String {
    let name = line(text.rsplit(['/', '\\']).next().unwrap_or_default());
    if matches!(name.as_str(), "" | "." | "..") {
        return "file".into();
    }
    let cut = |text: &str, most: usize| text.chars().take(most).collect::<String>();
    if name.chars().count() <= MAX_FILE {
        return name;
    }
    match name.rsplit_once('.') {
        // What is longer than this is no ending.
        Some((start, end)) if end.chars().count() <= 20 => {
            format!("{}.{end}", cut(start, MAX_FILE - 1 - end.chars().count()))
        }
        _ => cut(&name, MAX_FILE),
    }
}

/// As it stands in one part of a path, and in `filename*` of a header.
pub fn percent_encoded(text: &str) -> String {
    let mut all = String::new();
    for b in text.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => all.push(b.into()),
            _ => all.push_str(&format!("%{b:02X}")),
        }
    }
    all
}

/// Text of a tool that nobody can ask to write less: what is too long ends in `…`.
pub fn cut(text: &str) -> String {
    let text = block(text);
    if text.chars().nth(MAX_MESSAGE).is_none() {
        return text;
    }
    text.chars().take(MAX_MESSAGE - 1).chain(['…']).collect()
}

/// What a client marks its own message with. It is taken as it is.
pub fn nonce(text: &str) -> Result<(), ApiError> {
    if text.is_empty() || text.len() > MAX_NONCE || !text.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
        return Err(invalid(format!("Use 1 to {MAX_NONCE} letters, numbers and signs.")));
    }
    Ok(())
}

/// What somebody reacts with. It is taken as it is: which emoji there are changes every year.
pub fn emoji(text: &str) -> Result<(), ApiError> {
    let blank = |c: char| c.is_whitespace() || c.is_control();
    if text.len() > MAX_EMOJI || text.is_ascii() || text.contains(blank) {
        return Err(invalid("Use one emoji."));
    }
    Ok(())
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

/// What a channel is for. It may be empty.
pub fn topic(text: &str) -> Result<String, ApiError> {
    let topic = line(text);
    if topic.chars().count() > MAX_TOPIC { Err(too_long(MAX_TOPIC)) } else { Ok(topic) }
}

/// What somebody is doing. It may be empty.
pub fn status(text: &str) -> Result<String, ApiError> {
    let status = line(text);
    if status.chars().count() > MAX_STATUS { Err(too_long(MAX_STATUS)) } else { Ok(status) }
}

/// The name of a channel, without its `#`: contract.md, section 6, "Channel names".
pub fn channel_name(text: &str) -> Result<String, ApiError> {
    let name = text.trim();
    let name = name.strip_prefix('#').unwrap_or(name).to_lowercase();
    let name = name.split_whitespace().collect::<Vec<_>>().join("-");
    if name.is_empty() {
        return Err(invalid("Enter a name."));
    }
    if !name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_')) {
        return Err(invalid("Use letters, numbers, dashes and underscores."));
    }
    if name.chars().count() > MAX_NAME {
        return Err(too_long(MAX_NAME));
    }
    if !name.starts_with(char::is_alphanumeric) {
        return Err(invalid("Start with a letter or a number."));
    }
    // Digits alone are the id of a channel.
    if !name.contains(char::is_alphabetic) {
        return Err(invalid("Use at least one letter."));
    }
    Ok(name)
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

/// The handle for a bot that is called so: `Workshop bot` is `workshop-bot`. Somebody can have it already, or it can be a word
/// that nobody can have.
pub fn handle_of(name: &str) -> String {
    let inside = |c: char| matches!(c, 'a'..='z' | '0'..='9' | '.' | '_' | '-');
    let handle: String = name.to_lowercase().chars().map(|c| if inside(c) { c } else { '-' }).collect();
    let handle: String =
        handle.trim_start_matches(|c: char| !c.is_ascii_lowercase()).chars().take(MAX_HANDLE).collect();
    let handle = handle.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
    if handle.is_empty() { "hook".into() } else { handle.into() }
}

/// The handle of somebody who gives way: `mia-2`. Shorter at the end when it would be too long.
pub fn numbered(handle: &str, n: u32) -> String {
    let end = format!("-{n}");
    let start: String = handle.chars().take(MAX_HANDLE - end.len()).collect();
    start + &end
}

/// The names that no workspace can have, because the server has them or will: contract.md, section 1, "Addresses".
pub const OURS: [&str; 19] = [
    "account",
    "api",
    "assets",
    "docs",
    "files",
    "healthz",
    "hooks",
    "invite",
    "kit",
    "link",
    "login",
    "mcp",
    "new",
    "oidc",
    "server",
    "settings",
    "setup",
    "static",
    "workspaces",
];

/// The address of a workspace: `/harbour-bikes`, without its slash.
pub fn address(text: &str) -> Result<String, ApiError> {
    let address = text.trim().to_lowercase();
    if address.is_empty() {
        return Err(invalid("Enter an address."));
    }
    if !address.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-')) {
        return Err(invalid("Use small letters, numbers and dashes."));
    }
    if !(2..=32).contains(&address.len()) {
        return Err(invalid("Use 2 to 32 characters."));
    }
    if !address.starts_with(|c: char| c.is_ascii_lowercase()) || address.ends_with('-') {
        return Err(invalid("Start with a letter, and end with a letter or a number."));
    }
    if OURS.contains(&address.as_str()) {
        return Err(invalid("moot needs this address itself. Choose another."));
    }
    Ok(address)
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
    fn a_block_keeps_its_lines() {
        for (typed, block) in [
            ("one\r\ntwo\rthree\n\nfour", "one\ntwo\nthree\n\nfour"),
            ("\n \t\n    code\n  more \n\n ", "    code\n  more"),
            ("a\tb\u{0}c\u{7f}\u{9b}d", "a\tbcd"),
            ("👩‍🔧 مرحبا\u{200f}!", "👩‍🔧 مرحبا\u{200f}!"),
            (" \n\t\r\n\u{0}", ""),
            ("", ""),
        ] {
            assert_eq!(super::block(typed), block, "{typed:?}");
        }
    }

    #[test]
    fn a_file_name_is_no_path() {
        let long = |n: usize, end: &str| "é".repeat(n) + end;
        for (typed, name) in [
            ("plan.pdf", "plan.pdf"),
            ("../../x", "x"),
            ("a/b", "b"),
            ("C:\\x", "x"),
            ("a\0b", "ab"),
            ("a\r\nSet-Cookie: x=1", "a Set-Cookie: x=1"),
            ("\u{202e}gnp.exe", "gnp.exe"),
            ("", "file"),
            ("a/", "file"),
            (" .. ", "file"),
            (".", "file"),
            (".env", ".env"),
            (&long(196, ".pdf"), &long(196, ".pdf")),
            (&long(300, ".pdf"), &long(196, ".pdf")),
            (&long(300, ""), &long(200, "")),
            (&("a.".to_string() + &long(300, "")), &("a.".to_string() + &long(198, ""))),
        ] {
            assert_eq!(file_name(typed), name, "{typed:?}");
        }
        assert_eq!(percent_encoded("Plan ü/%\"'.pdf"), "Plan%20%C3%BC%2F%25%22%27.pdf");
    }

    #[test]
    fn an_emoji_is_short_and_has_no_space() {
        for good in
            ["🎉", "❤️", "👩‍❤️‍💋‍👨", "🏴\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}", "5️⃣", &"é".repeat(16)]
        {
            assert_eq!(emoji(good), Ok(()), "{good}");
        }
        for bad in
            ["", "a", ":tada:", "🎉 ", "🎉\u{3000}🎉", "🎉\n", "🎉\u{0}", "🎉\u{9b}", &format!("{}a", "é".repeat(16))]
        {
            assert_eq!(emoji(bad).map_err(|e| e.message), Err("Use one emoji.".into()), "{bad:?}");
        }
    }

    #[test]
    fn a_channel_name_has_one_form() {
        let of = |typed: &str| channel_name(typed).map_err(|e| e.message);
        for (typed, name) in [
            ("plans", "plans"),
            ("  #Summer \t Fair\u{3000}2025 ", "summer-fair-2025"),
            ("# plans", "plans"),
            ("2nd_floor-", "2nd_floor-"),
            ("ÉTÉ", "été"),
            ("田中", "田中"),
            ("أفكار", "أفكار"),
            (&"é".repeat(80), &"é".repeat(80)),
        ] {
            assert_eq!(of(typed), Ok(name.to_string()));
        }
        let (letters, start) = ("Use letters, numbers, dashes and underscores.", "Start with a letter or a number.");
        for (typed, why) in [
            (" ", "Enter a name."),
            ("#", "Enter a name."),
            ("##plans", letters),
            ("plans!", letters),
            ("a.b", letters),
            ("<b>", letters),
            ("a\u{200b}b", letters),
            ("🚲", letters),
            (&"é".repeat(81), "Use at most 80 characters."),
            ("-plans", start),
            ("_", start),
            ("2025", "Use at least one letter."),
            ("20-25", "Use at least one letter."),
        ] {
            assert_eq!(of(typed), Err(why.to_string()), "{typed}");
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

    #[test]
    fn who_gives_way_has_a_handle_too() {
        for (before, n, after) in [
            ("mia", 2, "mia-2".to_string()),
            (&"a".repeat(32), 2, "a".repeat(30) + "-2"),
            (&"a".repeat(30), 10, "a".repeat(29) + "-10"),
            ("all", 2, "all-2".into()),
        ] {
            assert_eq!(numbered(before, n), after);
            assert_eq!(handle(&after), Ok(after));
        }
    }

    #[test]
    fn a_browser_has_a_name() {
        for (agent, name) in [
            (
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_6 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) \
                 Version/26.0 Mobile/15E148 Safari/604.1",
                "Safari on iPhone",
            ),
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 \
                 Safari/537.36 Edg/143.0.0.0",
                "Edge on Windows",
            ),
            ("Mozilla/5.0 (X11; Linux x86_64; rv:146.0) Gecko/20100101 Firefox/146.0", "Firefox on Linux"),
            // Never a word of its own.
            ("Allow it. “Yes”", "Browser"),
        ] {
            assert_eq!(device(agent), name);
        }
    }

    #[test]
    fn a_bot_has_the_handle_of_its_name() {
        for (name, handle) in [
            ("Workshop bot", "workshop-bot".to_string()),
            ("  2nd Build!  ", "nd-build".into()),
            ("CI/CD — main", "ci-cd---main".into()),
            ("Lucía", "luc-a".into()),
            ("release.v2_x", "release.v2_x".into()),
            ("デプロイ", "hook".into()),
            ("1234", "hook".into()),
            ("🚲", "hook".into()),
            (&"a".repeat(80), "a".repeat(32)),
            // The 32nd character is a dash.
            (&format!("{} b", "a".repeat(31)), "a".repeat(31)),
        ] {
            assert_eq!(handle_of(name), handle);
            assert_eq!(super::handle(&handle), Ok(handle));
        }
        // Nobody can have it, so the bot gets the next one.
        assert_eq!((handle_of("Everyone"), numbered("everyone", 2)), ("everyone".into(), "everyone-2".into()));
        assert!(handle("everyone").is_err() && handle("everyone-2").is_ok());
    }

    #[test]
    fn what_is_too_long_is_cut() {
        for (text, cut) in [
            ("é".repeat(8000), "é".repeat(8000)),
            ("é".repeat(8001), "é".repeat(7999) + "…"),
            // What is not kept does not count.
            (" \r\n".repeat(9000) + &"a\r\n".repeat(4000), "a\n".repeat(4000).trim_end().into()),
        ] {
            assert_eq!(super::cut(&text), cut);
            assert_eq!(message(&cut), Ok(cut));
        }
    }

    #[test]
    fn an_address_has_one_form() {
        let of = |typed: &str| address(typed).map_err(|e| e.message);
        for (typed, address) in
            [("harbour-bikes", "harbour-bikes"), (" Team2 ", "team2"), ("ab", "ab"), (&"a".repeat(32), &"a".repeat(32))]
        {
            assert_eq!(of(typed), Ok(address.to_string()));
        }
        let (letters, start) =
            ("Use small letters, numbers and dashes.", "Start with a letter, and end with a letter or a number.");
        for (typed, why) in [
            (" ", "Enter an address."),
            ("..", letters),
            ("%2e%2e", letters),
            ("a%2fb", letters),
            ("a/b", letters),
            ("a b", letters),
            ("lucía", letters),
            ("a", "Use 2 to 32 characters."),
            (&"a".repeat(33), "Use 2 to 32 characters."),
            ("2nd", start),
            ("-a", start),
            ("a-", start),
        ] {
            assert_eq!(of(typed), Err(why.to_string()), "{typed}");
        }
        for ours in OURS {
            let why = "moot needs this address itself. Choose another.";
            assert_eq!(of(ours), Err(why.to_string()), "{ours}");
        }
        assert!(of("Api").is_err());
    }
}
