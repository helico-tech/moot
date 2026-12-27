//! The web app, compiled into the binary.

use axum::Router;
use axum::extract::{MatchedPath, Request};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::middleware::{self, Next};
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
pub async fn asset(method: Method, uri: Uri, headers: HeaderMap) -> Response {
    let res = answer(ASSETS, &method, uri.path());
    let kind = res.headers().get(header::CONTENT_TYPE);
    let is_page = kind.is_some_and(|kind| kind.as_bytes().starts_with(b"text/html"));
    match by_name(&headers) {
        // 307, so a browser never remembers it. It keeps what is behind the `#`.
        Some(origin) if is_page => {
            let to = format!("{origin}{}", uri.path_and_query().map_or("/", |path| path.as_str()));
            (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, to), (header::CACHE_CONTROL, "no-cache".into())])
                .into_response()
        }
        _ => res,
    }
}

/// The routes of the server, where a person who opens the address of a file that is not there for them gets a page and no JSON.
pub fn with_file_pages(routes: Router) -> Router {
    routes.layer(middleware::from_fn(file_page))
}

/// In place of a refusal: the app, which asks who is not signed in to do that, and says to anybody else that the file is gone.
/// The status stays, so a download fails as it did. The page is the same whatever the reason, as the JSON is.
async fn file_page(req: Request, next: Next) -> Response {
    let is_file =
        req.extensions().get::<MatchedPath>().is_some_and(|at| at.as_str() == "/{workspace}/files/{id}/{name}");
    let asked =
        (is_file && is_opened(req.headers())).then(|| (req.method().clone(), req.uri().clone(), req.headers().clone()));
    let res = next.run(req).await;
    let status = res.status();
    match asked {
        Some((method, uri, headers)) if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::NOT_FOUND) => {
            let mut page = asset(method, uri, headers).await;
            if page.status() == StatusCode::OK {
                *page.status_mut() = status;
            }
            page
        }
        _ => res,
    }
}

/// Whether somebody opens this address in a browser. On plain HTTP that says only what it would like to get. A picture in a page
/// and a program ask for no HTML.
fn is_opened(headers: &HeaderMap) -> bool {
    let has = |name, what| headers.get(name).and_then(|v| v.to_str().ok()).is_some_and(|v: &str| v.contains(what));
    has("sec-fetch-mode", "navigate") || has("accept", "text/html")
}

/// `http://localhost:8484` for who asks this machine by its number: browsers have no passkeys there, and another cookie.
fn by_name(headers: &HeaderMap) -> Option<String> {
    let get = |name| headers.get(name).and_then(|value: &HeaderValue| value.to_str().ok());
    let host = get("host")?;
    let port = host.strip_prefix("127.0.0.1").or_else(|| host.strip_prefix("[::1]"))?;
    let is_port = port.is_empty() || port.strip_prefix(':').is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
    (is_port && get("x-forwarded-proto") != Some("https")).then(|| format!("http://localhost{port}"))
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
    fn a_page_at_a_number_goes_to_localhost() {
        let of = |host: &'static str| by_name(&HeaderMap::from_iter([(header::HOST, HeaderValue::from_static(host))]));
        let to = |port: &str| Some(format!("http://localhost{port}"));
        for (host, expected) in [
            ("127.0.0.1:8484", to(":8484")),
            ("127.0.0.1", to("")),
            ("[::1]:8484", to(":8484")),
            ("localhost:8484", None),
            ("192.168.1.20:8484", None),
            ("127.0.0.1.example.com", None),
            ("127.0.0.10:8484", None),
            ("127.0.0.1:80@example.com", None),
        ] {
            assert_eq!(of(host), expected, "{host}");
        }
        // HTTPS ends at a proxy that asks this machine by its number: the browser is somewhere else.
        let mut proxied = HeaderMap::from_iter([(header::HOST, HeaderValue::from_static("127.0.0.1:8484"))]);
        proxied.insert("x-forwarded-proto", HeaderValue::from_static("https"));
        assert_eq!(by_name(&proxied), None);
    }

    #[test]
    fn files_are_only_read() {
        assert_eq!(answer(APP, &Method::HEAD, "/").status(), 200);
        let res = answer(APP, &Method::POST, "/");
        assert_eq!((res.status().as_u16(), &res.headers()["allow"]), (405, &HeaderValue::from_static("GET, HEAD")));
    }
}
