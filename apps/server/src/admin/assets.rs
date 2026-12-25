//! 콘솔의 화면 파일. `build.rs` 가 `ui/dist` 의 파일을 실행 파일에 넣는다. 화면은 로그인 전에 떠야 해서 그 목록의
//! 경로만 로그인 없이 연다. 빌드한 화면이 없으면 `/` 는 그 안내를 낸다. `script`·`style` 은 인라인으로 쓰지 않는다(CSP).

use axum::Router;
use axum::http::header;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;

use super::Shared;

/// (주소 경로, 내용).
type Files = &'static [(&'static str, &'static [u8])];

/// `ui/dist` 의 파일. `index.html` 이 없으면 비어 있다.
static FILES: Files = include!(concat!(env!("OUT_DIR"), "/ui_files.rs"));

const INDEX: &str = "/index.html";
const NO_STORE: &str = "no-store";

const NOT_BUILT: &str = "<!doctype html>\n<meta charset=\"utf-8\">\n<title>talkloft server</title>\n\
<p>The console UI was not built into this server.</p>\n<p>콘솔 화면이 빌드되지 않았습니다.</p>\n";

/// 화면 파일의 경로인가.
pub(super) fn is_screen_path(path: &str) -> bool {
    is_screen_path_in(FILES, path)
}

fn is_screen_path_in(files: Files, path: &str) -> bool {
    path == "/" || path == INDEX || files.iter().any(|(p, _)| *p == path)
}

pub(super) fn routes() -> Router<Shared> {
    routes_for(FILES)
}

fn routes_for<S: Clone + Send + Sync + 'static>(files: Files) -> Router<S> {
    let index = files
        .iter()
        .find(|(p, _)| *p == INDEX)
        .map(|(_, body)| *body);
    let page = get(move || async move {
        match index {
            Some(body) => file(INDEX, body),
            None => ([(header::CACHE_CONTROL, NO_STORE)], Html(NOT_BUILT)).into_response(),
        }
    });
    let router = Router::new().route("/", page.clone()).route(INDEX, page);
    files
        .iter()
        .filter(|(p, _)| *p != INDEX)
        .fold(router, |router, &(path, body)| {
            router.route(path, get(move || async move { file(path, body) }))
        })
}

fn file(path: &str, body: &'static [u8]) -> Response {
    let kind = match path.rsplit_once('.').map_or("", |(_, ext)| ext) {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    };
    // `/assets/` 의 파일은 이름에 내용의 해시가 있다. 그 밖은 옛 것이 남으면 없어진 자산을 불러 빈 화면이 된다.
    let cache = if path.starts_with("/assets/") {
        "public, max-age=31536000, immutable"
    } else {
        NO_STORE
    };
    let headers = [(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, cache)];
    (headers, body).into_response()
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use tower::ServiceExt;

    use super::*;

    const BUILT: Files = &[
        ("/index.html", b"<!doctype html><title>built</title>"),
        ("/assets/a.js", b"1"),
        ("/assets/a.css", b"a{}"),
        ("/favicon.svg", b"<svg/>"),
    ];

    async fn get(files: Files, path: &str) -> (u16, String, String) {
        let request = Request::get(path).body(Body::empty()).unwrap();
        let reply = routes_for::<()>(files).oneshot(request).await.unwrap();
        let status = reply.status().as_u16();
        let kind = reply
            .headers()
            .get("content-type")
            .map_or("", |v| v.to_str().unwrap())
            .to_owned();
        let body = to_bytes(reply.into_body(), 1 << 20).await.unwrap();
        (status, kind, String::from_utf8_lossy(&body).into_owned())
    }

    #[tokio::test]
    async fn without_a_built_ui_the_page_says_so() {
        for path in ["/", "/index.html"] {
            let (status, kind, body) = get(&[], path).await;
            assert_eq!(status, 200, "{path}");
            assert!(kind.starts_with("text/html"), "{kind}");
            assert!(body.contains("console UI was not built"), "{body}");
        }
    }

    #[tokio::test]
    async fn assets_have_types_and_unknown_files_are_404() {
        for path in ["/", "/index.html"] {
            let (status, kind, body) = get(BUILT, path).await;
            assert_eq!(status, 200, "{path}");
            assert!(kind.starts_with("text/html"), "{kind}");
            assert_eq!(body, "<!doctype html><title>built</title>", "{path}");
        }
        for (path, expected) in [
            ("/assets/a.js", "text/javascript"),
            ("/assets/a.css", "text/css"),
            ("/favicon.svg", "image/svg+xml"),
        ] {
            let (status, kind, _) = get(BUILT, path).await;
            assert_eq!(status, 200, "{path}");
            assert!(kind.starts_with(expected), "{path}: {kind}");
        }
        for path in ["/assets/none.js", "/assets/../index.html", "/assets/"] {
            assert_eq!(get(BUILT, path).await.0, 404, "{path}");
        }
    }

    #[tokio::test]
    async fn only_hashed_assets_are_kept() {
        async fn cache(files: Files, path: &str) -> String {
            let request = Request::get(path).body(Body::empty()).unwrap();
            let reply = routes_for::<()>(files).oneshot(request).await.unwrap();
            let value = reply.headers().get("cache-control");
            value.map_or("", |v| v.to_str().unwrap()).to_owned()
        }
        for path in ["/", "/index.html", "/favicon.svg"] {
            assert_eq!(cache(BUILT, path).await, "no-store", "{path}");
        }
        assert_eq!(cache(&[], "/").await, "no-store");
        for path in ["/assets/a.js", "/assets/a.css"] {
            assert_eq!(
                cache(BUILT, path).await,
                "public, max-age=31536000, immutable",
                "{path}"
            );
        }
    }

    #[test]
    fn only_listed_paths_open_without_a_login() {
        for path in ["/", "/index.html", "/assets/a.js", "/favicon.svg"] {
            assert!(is_screen_path_in(BUILT, path), "{path}");
        }
        for path in [
            "/assets/none.js",
            "/assets/",
            "/assets",
            "/assets/../api/overview",
            "/assets/a.js/",
            "/api/overview",
        ] {
            assert!(!is_screen_path_in(BUILT, path), "{path}");
        }
        assert!(!is_screen_path_in(&[], "/assets/a.js"));
        assert!(is_screen_path_in(&[], "/"));
    }
}
