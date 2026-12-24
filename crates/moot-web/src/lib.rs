//! The web app, compiled into the binary.

use axum::http::{HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};

/// One file of the web app.
pub struct Asset {
    /// Where it is served: `/assets/index-CoXF98U1.js`.
    pub path: &'static str,
    /// Its `Content-Type`.
    pub kind: &'static str,
    /// Whether `bytes` is packed.
    pub gzip: bool,
    pub bytes: &'static [u8],
}

/// Every file of `ui/dist`. Empty when the binary was built without the web app.
pub static ASSETS: &[Asset] = include!(concat!(env!("OUT_DIR"), "/assets.rs"));

const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob: data:; \
    font-src 'self'; connect-src 'self'; media-src 'self'; manifest-src 'self'; worker-src 'self'; base-uri 'none'; \
    form-action 'self'; frame-ancestors 'none'";

/// What a binary without the web app answers instead of a page. No file has this path.
const NOT_BUILT: Asset =
    Asset { path: "/", kind: "text/html; charset=utf-8", gzip: false, bytes: include_bytes!("not-built.html") };
const NOT_BUILT_POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'";

/// Answers everything that the router has no route for: its fallback.
pub async fn asset(method: Method, uri: Uri) -> Response {
    answer(ASSETS, &method, uri.path())
}

/// The file at this path out of `assets`, or the app itself, which has its own page for an unknown address.
pub fn answer(assets: &[Asset], method: &Method, path: &str) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return (StatusCode::METHOD_NOT_ALLOWED, [(header::ALLOW, "GET, HEAD")]).into_response();
    }
    let find = |path| assets.iter().find(|asset| asset.path == path);
    let hashed = path.starts_with("/assets/");
    let file = match find(path) {
        Some(file) => file,
        // A file of an older or a newer moot. With the page in its place a browser would run HTML as a script.
        None if hashed => return (StatusCode::NOT_FOUND, [(header::CACHE_CONTROL, "no-cache")]).into_response(),
        None => find("/index.html").unwrap_or(&NOT_BUILT),
    };
    let headers = [
        (header::CONTENT_TYPE, file.kind),
        (header::CONTENT_SECURITY_POLICY, if file.path == NOT_BUILT.path { NOT_BUILT_POLICY } else { POLICY }),
        (header::CACHE_CONTROL, if hashed { "public, max-age=31536000, immutable" } else { "no-cache" }),
    ];
    let mut res = (headers, file.bytes).into_response();
    if file.gzip {
        res.headers_mut().insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    }
    res
}

#[cfg(test)]
mod tests {
    use axum::body::HttpBody;

    use super::*;

    const APP: &[Asset] = &[
        Asset { path: "/assets/index-1.js", kind: "text/javascript; charset=utf-8", gzip: true, bytes: b"js" },
        Asset { path: "/index.html", kind: "text/html; charset=utf-8", gzip: false, bytes: b"index" },
        Asset { path: "/theme.js", kind: "text/javascript; charset=utf-8", gzip: true, bytes: b"theme.js" },
    ];

    /// The status, the length of the body, and the headers of these names.
    fn get<const N: usize>(assets: &[Asset], path: &str, names: [&str; N]) -> (u16, u64, [String; N]) {
        let res = answer(assets, &Method::GET, path);
        let header = |name| res.headers().get(name).map_or("", |v| v.to_str().unwrap()).to_string();
        (res.status().as_u16(), res.body().size_hint().exact().unwrap(), names.map(header))
    }

    #[test]
    fn a_file_has_its_own_headers() {
        let names = ["content-type", "cache-control", "content-encoding"];
        let is = |file: &Asset, cache: &str| {
            let encoding = if file.gzip { "gzip" } else { "" };
            (200, file.bytes.len() as u64, [file.kind, cache, encoding].map(String::from))
        };
        assert_eq!(get(APP, "/assets/index-1.js", names), is(&APP[0], "public, max-age=31536000, immutable"));
        assert_eq!(get(APP, "/theme.js", names), is(&APP[2], "no-cache"));
        for page in ["/", "/index.html", "/c/1", "/nothing/here.there", "/assets", "/../assets/index-1.js"] {
            assert_eq!(get(APP, page, names), is(&APP[1], "no-cache"), "{page}");
        }
    }

    #[test]
    fn a_missing_asset_is_not_the_page() {
        for assets in [APP, &[]] {
            let gone = get(assets, "/assets/index-0.js", ["cache-control"]);
            assert_eq!(gone, (404, 0, ["no-cache".to_string()]));
        }
    }

    #[test]
    fn without_the_web_app_there_is_a_page_that_says_so() {
        let (status, size, [kind]) = get(&[], "/c/1", ["content-type"]);
        assert_eq!((status, size, kind.as_str()), (200, NOT_BUILT.bytes.len() as u64, NOT_BUILT.kind));
    }

    #[test]
    fn files_are_only_read() {
        assert_eq!(answer(APP, &Method::HEAD, "/").status(), 200);
        let res = answer(APP, &Method::POST, "/");
        assert_eq!((res.status().as_u16(), &res.headers()["allow"]), (405, &HeaderValue::from_static("GET, HEAD")));
    }
}
