//! The same inline content and file metadata for both hosts and the byte route.
use base64::Engine;
use base64::alphabet;
use base64::engine::DecodePaddingMode;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use moot_api::{ApiError, ErrorCode, File, FileUpload, Time, UploadFile};
use sha2::{Digest, Sha256};

use crate::{input::invalid, store::NewFile, text};

/// The most bytes in `content`: with that a call is still below the most of a request.
const CONTENT: usize = 180_000;

/// What `file.upload` was told of the file that is to come.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Coming {
    pub name: String,
    pub said: Option<String>,
    pub shown: Option<(u16, u16)>,
}

pub const DEFAULT_LIMIT: u64 = 50_000_000;

pub fn address(here: &str, (key, until): (String, Time)) -> FileUpload {
    let upload_url = format!("{here}/api/v1/files?key={key}");
    FileUpload { file: None, upload_url: Some(upload_url), expires_at: Some(until) }
}

/// Both hosts pass the name through text::file_name at entry. A key refuses forms but ignores other metadata.
pub fn raw(
    granted: Option<Coming>,
    content_type: Option<&str>,
    name: Option<String>,
    width: Option<&str>,
    height: Option<&str>,
) -> Result<Coming, ApiError> {
    let kind = content_type.and_then(said);
    if kind.as_deref() == Some("multipart/form-data") {
        return Err(invalid("Send the bytes of the file as the body, not as a form: curl --data-binary @plan.pdf"));
    }
    if let Some(coming) = granted {
        return Ok(coming);
    }
    let name = name.ok_or_else(|| invalid("Say what the file is called: ?name=plan.pdf.").at("name"))?;
    let side = |value: &str| value.parse::<u16>().ok().filter(|side| *side > 0);
    Ok(Coming { name, said: kind, shown: width.and_then(side).zip(height.and_then(side)) })
}

/// `50 MB`
pub fn size(bytes: u64) -> String {
    let (count, unit) = match bytes {
        1_000_000.. => (bytes as f64 / 1e6, "MB"),
        1_000.. => (bytes as f64 / 1e3, "KB"),
        _ => (bytes as f64, "bytes"),
    };
    format!("{} {unit}", (count * 10.0).round() / 10.0)
}

pub fn too_big(name: &str, limit: u64) -> ApiError {
    ApiError::new(ErrorCode::TooLarge, format!("{name} is too big. The limit is {}.", size(limit)))
}

pub fn split(input: UploadFile) -> (Coming, Option<String>) {
    let UploadFile { name, content, r#type, width, height } = input;
    let coming =
        Coming { name: text::file_name(&name), said: r#type.as_deref().and_then(said), shown: width.zip(height) };
    (coming, content)
}

impl Coming {
    pub fn complete(self, head: &[u8], size: u64, sha256: String) -> NewFile {
        let kind = kind(&head[..head.len().min(HEAD)], self.said.as_deref());
        let shown = self.shown.filter(|_| kind.starts_with("image/"));
        NewFile { name: self.name, kind, size, sha256, shown }
    }

    pub fn inline(self, bytes: &[u8]) -> NewFile {
        self.complete(bytes, bytes.len() as u64, digest(&Sha256::digest(bytes)))
    }
}

pub(crate) fn digest(hash: &[u8]) -> String {
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn uploaded(file: File) -> FileUpload {
    FileUpload { file: Some(file), upload_url: None, expires_at: None }
}

pub fn empty() -> ApiError {
    invalid("This file is empty.")
}

/// The bytes in `content`. Many programs break base64 into lines, and some leave out the `=` at its end.
pub fn decoded(content: &str) -> Result<Vec<u8>, ApiError> {
    decode(content).map_err(|e| e.at("content"))
}

fn decode(content: &str) -> Result<Vec<u8>, ApiError> {
    const EITHER: GeneralPurpose = GeneralPurpose::new(
        &alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    let content: Vec<u8> = content.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let bytes = EITHER.decode(content).map_err(|_| invalid("This is not base64."))?;
    if bytes.is_empty() {
        return Err(empty());
    }
    if bytes.len() > CONTENT {
        let text = "content takes a file of up to 180 KB. Leave it out, and send the bytes to the upload_url.";
        return Err(ApiError::new(ErrorCode::TooLarge, text));
    }
    Ok(bytes)
}

/// What a browser shows in place. Everything else is a download.
pub(crate) const SHOWN: [&str; 13] = [
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "image/avif",
    "video/mp4",
    "video/quicktime",
    "audio/mp4",
    "video/webm",
    "audio/mpeg",
    "audio/ogg",
    "audio/wav",
    "application/pdf",
];
/// How many bytes `found` looks at.
pub const HEAD: usize = 12;

/// The one of [`SHOWN`] that these first bytes are.
fn found(head: &[u8]) -> Option<&'static str> {
    let at = |from: usize| head.get(from..).unwrap_or_default();
    Some(match head {
        _ if head.starts_with(b"\x89PNG\r\n\x1a\n") => "image/png",
        _ if head.starts_with(b"\xff\xd8\xff") => "image/jpeg",
        _ if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") => "image/gif",
        _ if head.starts_with(b"RIFF") && at(8).starts_with(b"WEBP") => "image/webp",
        _ if head.starts_with(b"RIFF") && at(8).starts_with(b"WAVE") => "audio/wav",
        _ if at(4).starts_with(b"ftyp") => match at(8) {
            b"avif" => "image/avif",
            b"qt  " => "video/quicktime",
            b"M4A " => "audio/mp4",
            b"isom" | b"iso2" | b"mp41" | b"mp42" | b"avc1" | b"M4V " => "video/mp4",
            _ => return None,
        },
        _ if head.starts_with(b"\x1a\x45\xdf\xa3") => "video/webm",
        _ if [&b"ID3"[..], b"\xff\xfb", b"\xff\xf3", b"\xff\xf2"].iter().any(|b| head.starts_with(b)) => "audio/mpeg",
        _ if head.starts_with(b"OggS") => "audio/ogg",
        _ if head.starts_with(b"%PDF-") => "application/pdf",
        _ => return None,
    })
}

/// What a client says of the type of a file: `text/plain`, when it has the form of one. What `curl` says of all that it sends is none.
pub fn said(text: &str) -> Option<String> {
    let said = text.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    let token =
        |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&b));
    let fine = said.len() <= 127 && said.split_once('/').is_some_and(|(kind, sub)| token(kind) && token(sub));
    (fine && said != "application/x-www-form-urlencoded").then_some(said)
}

/// The type of a file: what its first bytes are, and else what the client says, as long as nothing is shown because of that.
fn kind(head: &[u8], said: Option<&str>) -> String {
    match (found(head), said.and_then(self::said)) {
        (Some(kind), _) => kind.into(),
        (None, Some(said)) if !SHOWN.contains(&said.as_str()) && said != "text/html" => said,
        _ => "application/octet-stream".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_bytes_say_what_it_is() {
        for (head, said, is) in [
            (&b"\x89PNG\r\n\x1a\nIHDR"[..], Some("text/html"), "image/png"),
            (b"\xff\xd8\xff\xe0", None, "image/jpeg"),
            (b"GIF87a", None, "image/gif"),
            (b"GIF89a=1;/*<script", Some("text/javascript"), "image/gif"),
            (b"RIFF\0\0\0\0WEBP", None, "image/webp"),
            (b"RIFF\0\0\0\0WAVE", None, "audio/wav"),
            (b"RIFF\0\0\0\0AVI ", Some("video/avi"), "video/avi"),
            (b"\0\0\0\x1cftypavif", None, "image/avif"),
            (b"\0\0\0\x1cftypqt  ", None, "video/quicktime"),
            (b"\0\0\0\x1cftypM4A ", None, "audio/mp4"),
            (b"\0\0\0\x1cftypisom", None, "video/mp4"),
            (b"\0\0\0\x1cftypM4V ", None, "video/mp4"),
            (b"\0\0\0\x1cftypheic", Some("image/heic"), "image/heic"),
            (b"\0\0\0\x1cftypheic", Some("video/mp4"), "application/octet-stream"),
            (b"\x1a\x45\xdf\xa3", None, "video/webm"),
            (b"ID3\x04", None, "audio/mpeg"),
            (b"\xff\xfb\x90", None, "audio/mpeg"),
            (b"OggS", None, "audio/ogg"),
            (b"%PDF-1.7", Some("text/plain"), "application/pdf"),
            (b"<html>", Some("image/png"), "application/octet-stream"),
            (b"<html>", Some("Text/HTML; charset=utf-8"), "application/octet-stream"),
            (b"<svg>", Some("image/svg+xml"), "image/svg+xml"),
            (b"hi", Some("Text/Plain; charset=utf-8"), "text/plain"),
            (b"hi", None, "application/octet-stream"),
            (b"hi", Some("text"), "application/octet-stream"),
            (b"hi", Some("text/"), "application/octet-stream"),
            (b"hi", Some("a/b/c"), "application/octet-stream"),
            (b"hi", Some("te xt/plain"), "application/octet-stream"),
            (b"hi", Some("application/x-www-form-urlencoded"), "application/octet-stream"),
            (b"hi", Some(&format!("a/{}", "b".repeat(126))), "application/octet-stream"),
            (b"", None, "application/octet-stream"),
        ] {
            assert_eq!(kind(head, said), is, "{head:?}, {said:?}");
        }
    }
}
