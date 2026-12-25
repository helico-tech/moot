//! Who a text names: contract.md, section 6, "Mentions in text". The web app reads the same rules in `lib/mentions.ts`.

use std::collections::BTreeSet;

/// What stands behind an `@` in a text.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Named {
    /// In small letters. Nobody has to have one of them.
    pub handles: BTreeSet<String>,
    /// `@channel`: everyone in it.
    pub channel: bool,
}

pub fn named(text: &str) -> Named {
    let text = without_code(text);
    let mut named = Named::default();
    let mut before = None;
    for (at, c) in text.char_indices() {
        let starts = c == '@' && !before.is_some_and(|b: char| b.is_alphanumeric() || "_@/.\\-".contains(b));
        before = Some(c);
        if !starts {
            continue;
        }
        let rest = &text[at + 1..];
        let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || "._-".contains(c))).unwrap_or(rest.len());
        match rest[..end].trim_end_matches(['.', '_', '-']).to_ascii_lowercase() {
            name if name.is_empty() => {}
            name if name == "channel" => named.channel = true,
            name => {
                named.handles.insert(name);
            }
        }
    }
    named
}

/// A line that can start or end a block of code: its sign, how many of them, and what stands behind them.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let inside = line.trim_start_matches(' ');
    let sign = inside.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let rest = inside.trim_start_matches(sign);
    let count = inside.len() - rest.len();
    (line.len() - inside.len() <= 3 && count >= 3).then_some((sign, count, rest))
}

/// A space in place of each piece of code.
fn without_code(text: &str) -> String {
    let mut lines = String::with_capacity(text.len());
    let mut open: Option<(char, usize)> = None;
    for line in text.split('\n') {
        match (open, fence(line)) {
            (None, Some((sign, count, rest))) if sign == '~' || !rest.contains('`') => {
                open = Some((sign, count));
                lines.push(' ');
            }
            (None, _) => lines.push_str(line),
            (Some((sign, count)), Some((same, more, rest)))
                if same == sign && more >= count && rest.trim().is_empty() =>
            {
                open = None;
            }
            (Some(_), _) => continue,
        }
        lines.push('\n');
    }

    // Each run of backticks: where it starts and where it ends.
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (at, _) in lines.match_indices('`') {
        match runs.last_mut() {
            Some((_, end)) if *end == at => *end += 1,
            _ => runs.push((at, at + 1)),
        }
    }
    let (mut out, mut done, mut i) = (String::with_capacity(lines.len()), 0, 0);
    while let Some(&(start, end)) = runs.get(i) {
        i += 1;
        // Up to the next run of the same length. Without one they are letters.
        if let Some(next) = runs[i..].iter().position(|(from, to)| to - from == end - start) {
            out.push_str(&lines[done..start]);
            out.push(' ');
            done = runs[i + next].1;
            i += next + 1;
        }
    }
    out.push_str(&lines[done..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Those of the text, in the order of the alphabet.
    fn of(text: &str) -> Vec<String> {
        let Named { handles, channel } = named(text);
        handles.into_iter().chain(channel.then(|| "@channel".into())).collect()
    }

    /// The table of the contract. `lib/mentions.test.tsx` has the same one, without `\@anna`.
    #[test]
    fn the_table() {
        for (text, names) in [
            ("hi @anna", &["anna"][..]),
            ("@Anna, look", &["anna"]),
            ("@anna.", &["anna"]),
            ("@anna's turn", &["anna"]),
            ("(@anna) **@ben**", &["anna", "ben"]),
            ("@anna-lee and @anna.lee", &["anna-lee", "anna.lee"]),
            ("@anna@ben", &["anna"]),
            ("`open @anna", &["anna"]),
            ("mail anna@ben.nl", &[]),
            ("https://x.nl/@anna", &[]),
            (r"\@anna", &[]),
            ("@@anna", &[]),
            ("é@anna", &[]),
            ("@1anna", &["1anna"]), // which no handle can be
            ("`@anna`", &[]),
            ("```\n@anna\n```", &[]),
            ("``a ` @anna`` @ben", &["ben"]),
            ("@channel @here @everyone", &["everyone", "here", "@channel"]),
        ] {
            assert_eq!(of(text), names, "{text:?}");
        }
    }

    #[test]
    fn code_is_what_markdown_says_it_is() {
        for (text, names) in [
            ("before @anna\n```js\n@ben\n```\nafter @cara", &["anna", "cara"][..]),
            ("   ~~~~ js\n@anna\n~~~\n```\n@ben\n~~~~~  \n@cara", &["cara"]),
            ("```\n@anna", &[]),
            ("```\n@anna\n``` no end\n@ben", &[]),
            // Four spaces, two backticks, and one with its end on the same line start no block.
            ("    ```\n@anna", &["anna"]),
            ("``\n@anna", &["anna"]),
            ("```a``` @anna\n@ben", &["anna", "ben"]),
            ("`a`@anna `b\n@ben` @cara", &["anna", "cara"]),
            ("`` ` @anna", &["anna"]),
            ("@-_. @ @", &[]),
            ("🎉@anna 田@ben", &["anna"]),
        ] {
            assert_eq!(of(text), names, "{text:?}");
        }
    }
}
