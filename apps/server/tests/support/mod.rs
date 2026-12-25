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
