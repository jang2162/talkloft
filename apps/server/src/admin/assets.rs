//! 콘솔의 화면 파일. 화면은 로그인 전에 떠야 해서 여기 적은 경로만 로그인 없이 연다. 아직 빌드한 파일이 없어 그
//! 안내를 낸다. `script`·`style` 은 인라인으로 쓰지 않는다(CSP).

use axum::Router;
use axum::http::StatusCode;
use axum::response::Html;
use axum::routing::get;

use super::Shared;

const NOT_BUILT: &str = "<!doctype html>\n<meta charset=\"utf-8\">\n<title>talkloft server</title>\n\
<p>The console screen is not built into this server.</p>\n<p>콘솔 화면이 빌드되지 않았다.</p>\n";

/// 화면 파일의 경로인가.
pub(super) fn is_screen_path(path: &str) -> bool {
    path == "/" || path == "/index.html" || path.starts_with("/assets/")
}

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/", get(page))
        .route("/index.html", get(page))
        .route("/assets/{*file}", get(async || StatusCode::NOT_FOUND))
}

async fn page() -> Html<&'static str> {
    Html(NOT_BUILT)
}
