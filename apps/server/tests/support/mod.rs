//! 통합 서버 시험의 공용 도구. 옛 두 서버의 도구([`sync`], [`relay`])와 서버를 여는 함수.

#![allow(dead_code)]

pub mod relay;
pub mod sync;

use std::path::Path;

use talkloft_server::{Roles, Server, ServerOptions};

pub fn options(data_dir: &Path, roles: &str) -> ServerOptions {
    ServerOptions {
        data_dir: data_dir.to_owned(),
        roles: roles.parse::<Roles>().unwrap(),
        public_url: None,
        admin: None,
        migrate_on_start: true,
        max_sessions: talkloft_relay::session::MAX_SESSIONS,
        trust_proxy: None,
    }
}

/// tokio 런타임 안에서 부른다.
pub fn open(data_dir: &Path, roles: &str) -> Server {
    Server::open(options(data_dir, roles)).unwrap()
}

/// 데이터 폴더에 `relay/relay.yaml` 을 쓴다.
pub fn write_relay_yaml(data_dir: &Path, yaml: &str) -> std::path::PathBuf {
    let dir = data_dir.join("relay");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("relay.yaml");
    std::fs::write(&path, yaml).unwrap();
    path
}

/// 상대가 답을 마치기 전에 연결을 끊었는가. 서버가 본문을 다 읽지 않고 답한 뒤 닫으면, 아직 본문을 보내던 클라이언트는 답
/// 대신 이것을 볼 수 있다. 커널이 먼저 알리면 입출력 오류(ECONNRESET·EPIPE)이고, hyper 가 닫힌 것을 먼저 읽으면
/// `IncompleteMessage` 다. 연결 실패와 시간 초과는 여기에 들지 않는다.
pub fn connection_dropped(error: &reqwest::Error) -> bool {
    use std::io::ErrorKind::{BrokenPipe, ConnectionReset};
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(err) = source {
        if let Some(io) = err.downcast_ref::<std::io::Error>()
            && matches!(io.kind(), ConnectionReset | BrokenPipe)
        {
            return true;
        }
        if let Some(http) = err.downcast_ref::<hyper::Error>()
            && http.is_incomplete_message()
        {
            return true;
        }
        source = err.source();
    }
    false
}
