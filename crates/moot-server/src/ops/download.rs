//! Inline answers, byte ranges and the headers that keep untrusted files out of the web app.
use crate::{input::invalid, text, upload::SHOWN};
use base64::{Engine, engine::general_purpose::STANDARD};
use moot_api::{ApiError, File, FileDownload, Time};

/// The pictures that an agent can look at, and the most bytes of one.
pub const PICTURES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];
const PICTURE: u64 = 1_000_000;
/// The most characters of anything else in an answer. With the rest of it that is below the 50,000 of MCP.
const TEXT: usize = 40_000;

pub fn valid_digest(sha256: &str) -> bool {
    sha256.len() == 64 && sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn answer(
    here: &str,
    file: File,
    (key, expires_at): (String, Time),
    content: Option<(String, bool)>,
) -> FileDownload {
    let name = text::percent_encoded(&file.name);
    let download_url = format!("{here}/files/{}/{name}?key={key}", file.id);
    let (content, content_is_base64) = content.map_or((None, false), |(content, is)| (Some(content), is));
    FileDownload { file, download_url, expires_at, content, content_is_base64 }
}

fn too_big() -> ApiError {
    invalid("This file is too big for that. Use the download_url.").at("inline")
}

/// Before allocating a buffer or reading any bytes. A character has up to four bytes.
pub fn check_inline(file: &File) -> Result<(), ApiError> {
    let picture = PICTURES.contains(&file.r#type.as_str());
    if file.size > if picture { PICTURE } else { 4 * TEXT as u64 } {
        return Err(too_big());
    }
    Ok(())
}

pub fn inline(file: &File, bytes: &[u8]) -> Result<(String, bool), ApiError> {
    if PICTURES.contains(&file.r#type.as_str()) {
        return Ok((STANDARD.encode(bytes), true));
    }
    let is_plain = |text: &&str| !text.contains(|c: char| c.is_control() && !matches!(c, '\t' | '\n' | '\r'));
    let (content, is_base64) = match std::str::from_utf8(bytes).ok().filter(is_plain) {
        Some(text) => (text.to_string(), false),
        None => (STANDARD.encode(bytes), true),
    };
    // As JavaScript counts them, because that is what counts the answer: an emoji is two.
    if content.encode_utf16().count() > TEXT { Err(too_big()) } else { Ok((content, is_base64)) }
}

#[derive(serde::Serialize)]
pub struct Delivery {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub start: u64,
    pub count: u64,
}

pub fn no_part() -> ApiError {
    invalid("This file has no such part.")
}

pub fn delivery<'a>(
    file: &File,
    digest: &str,
    asked: Option<&str>,
    if_range: Option<&[u8]>,
    mut cached: impl Iterator<Item = &'a str>,
) -> Delivery {
    let tag = format!("\"{digest}\"");
    let has =
        |given: &str| given.trim() == "*" || given.split(',').any(|one| one.trim().trim_start_matches("W/") == tag);
    let part = asked
        .filter(|_| if_range.is_none_or(|value| value == tag.as_bytes()))
        .map_or(Range::Whole, |asked| range(asked, file.size));
    let (status, start, count) = if cached.any(has) {
        (304, 0, 0)
    } else {
        match part {
            Range::Whole => (200, 0, file.size),
            Range::Part { start, count } => (206, start, count),
            Range::Bad => {
                return Delivery {
                    status: 416,
                    headers: vec![("content-range", format!("bytes */{}", file.size))],
                    start: 0,
                    count: 0,
                };
            }
        }
    };
    let shown = SHOWN.contains(&file.r#type.as_str());
    let plain = |c: char| if c.is_ascii_graphic() && !matches!(c, '"' | '\\') || c == ' ' { c } else { '_' };
    let (way, name) = (if shown { "inline" } else { "attachment" }, file.name.chars().map(plain).collect::<String>());
    let name = format!("{way}; filename=\"{name}\"; filename*=UTF-8''{}", text::percent_encoded(&file.name));
    let policy = "default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'; sandbox";
    let mut headers = vec![
        ("content-type", if shown { file.r#type.clone() } else { "application/octet-stream".into() }),
        ("content-disposition", name),
        ("x-content-type-options", "nosniff".into()),
        ("content-security-policy", policy.into()),
        ("cross-origin-resource-policy", "same-origin".into()),
        // The browser asks each time, so whoever leaves the channel has no more access.
        ("cache-control", "private, no-cache".into()),
        ("etag", tag),
        ("accept-ranges", "bytes".into()),
    ];
    if status != 304 {
        headers.push(("content-length", count.to_string()));
    }
    if status == 206 {
        headers.push(("content-range", format!("bytes {start}-{}/{}", start + count - 1, file.size)));
    }
    Delivery { status, headers, start, count }
}

#[derive(Debug, PartialEq)]
enum Range {
    Whole,
    Part { start: u64, count: u64 },
    Bad,
}

/// `bytes=0-499`, `bytes=500-` or `bytes=-500`: the last 500. In another unit it asks for nothing that moot knows, so it gets all of it.
fn range(asked: &str, size: u64) -> Range {
    // More than one part: the whole file is a right answer too.
    if asked.contains(',') {
        return Range::Whole;
    }
    let number = |text: &str| if text.bytes().all(|b| b.is_ascii_digit()) { text.parse::<u64>().ok() } else { None };
    let Some(part) = asked.trim().strip_prefix("bytes=") else { return Range::Whole };
    let Some((from, to)) = part.split_once('-') else { return Range::Bad };
    let (start, end) = match (number(from), number(to)) {
        (Some(start), Some(last)) if start <= last => (start, size.min(last.saturating_add(1))),
        (Some(start), None) if to.is_empty() => (start, size),
        (None, Some(count)) if from.is_empty() => (size.saturating_sub(count), size),
        _ => return Range::Bad,
    };
    if start < end { Range::Part { start, count: end - start } } else { Range::Bad }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_part_of_a_file() {
        let part = |start, count| Range::Part { start, count };
        for (asked, is) in [
            ("bytes=0-0", part(0, 1)),
            ("bytes=2-4", part(2, 3)),
            ("bytes=2-", part(2, 8)),
            ("bytes=2-99", part(2, 8)),
            ("bytes=0-18446744073709551615", part(0, 10)),
            ("bytes=-3", part(7, 3)),
            ("bytes=-99", part(0, 10)),
            ("bytes=0-1,4-5", Range::Whole),
            ("bytes=10-", Range::Bad),
            ("bytes=-0", Range::Bad),
            ("bytes=4-2", Range::Bad),
            ("bytes=-", Range::Bad),
            ("bytes=+1-2", Range::Bad),
            ("bytes=a-b", Range::Bad),
            ("bytes=99999999999999999999-", Range::Bad),
            ("bytes=2", Range::Bad),
            ("lines=1-2", Range::Whole),
            ("", Range::Whole),
        ] {
            assert_eq!(range(asked, 10), is, "{asked}");
        }
    }
}
