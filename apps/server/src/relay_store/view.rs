//! 콘솔이 읽는 `relay.yaml` 한 판. 판 번호·항목·상태·직전 판을 한 번 읽은 같은 바이트에서 낸다 — 따로 읽으면 옛
//! 항목에 새 판 번호가 붙어, 그 사이의 변경을 거절 없이 덮는다.

use std::io;
use std::path::Path;

use serde_json::{Map, Value};
use talkloft_relay::RelayConfig;
use talkloft_relay::config::{ConfigError, Place, RelayDocument};
use talkloft_relay::keys::KeyRef;
use talkloft_relay::upstream::Upstreams;
use talkloft_relay_proto::UpstreamStatus;

use super::save::{KEY_DIR, PREVIOUS_FILE, read_if_any, revision_of};
use super::{RelayState, RelayStore, evaluate, places, unreadable, without_path};

pub struct RelayView {
    pub revision: String,
    /// 까닭의 줄에 키 참조와 파일 경로가 없다.
    pub state: RelayState,
    /// 거짓이면 파일이 틀려 항목이 비어 있고 저장이 거절된다.
    pub editable: bool,
    pub stt: Vec<ViewEntry>,
    pub llm: Vec<ViewEntry>,
    /// 되돌릴 수 있는 직전 판의 (stt, llm) ID.
    pub previous: Option<(Vec<String>, Vec<String>)>,
}

pub struct ViewEntry {
    pub id: String,
    /// `id`·`api_key`·`allow_cloud` 를 뺀 칸 전부.
    pub settings: Map<String, Value>,
    pub allow_cloud: bool,
    pub key: SavedKey,
    pub place: Place,
    pub status: UpstreamStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedKey {
    None,
    /// 콘솔이 저장한 키 파일.
    Saved,
    /// 운영자가 직접 쓴 `env:`·`file:` 참조.
    Server,
}

impl RelayStore {
    /// 블로킹 일이다. 도는 업스트림은 바꾸지 않는다.
    pub fn view(&self) -> RelayView {
        let _changing = self.lock();
        let current = read_if_any(&self.config);
        let revision = match &current {
            Ok(bytes) => revision_of(bytes.as_deref()),
            Err(_) => "unreadable".to_owned(),
        };
        let file = match current {
            Ok(Some(bytes)) => self.parsed(&self.config, bytes).map(Some),
            Ok(None) => Ok(None),
            Err(e) => Err(cannot_read(&self.config, e)),
        };
        let (config, document) = match &file {
            Ok(Some((config, document))) => (Ok(config.clone()), document.clone()),
            Ok(None) => (Ok(RelayConfig::empty()), RelayDocument::default()),
            Err(e) => (Err(e.clone()), RelayDocument::default()),
        };
        let editable = config.is_ok();
        let running = self.app.upstreams();
        let (stt, llm) = match &config {
            Ok(config) => (
                config
                    .stt
                    .iter()
                    .zip(document.stt)
                    .map(|(u, map)| {
                        let status = status_of(&running, &u.id, &u.place, true);
                        self.entry(&u.id, map, u.api_key.as_ref(), &u.place, status)
                    })
                    .collect(),
                config
                    .llm
                    .iter()
                    .zip(document.llm)
                    .map(|(u, map)| {
                        let status = status_of(&running, &u.id, &u.place, false);
                        self.entry(&u.id, map, u.api_key.as_ref(), &u.place, status)
                    })
                    .collect(),
            ),
            Err(_) => (Vec::new(), Vec::new()),
        };
        let state = match evaluate(config).0 {
            RelayState::MissingKeys(why) => RelayState::MissingKeys(unreadable(places(why))),
            RelayState::Invalid(why) => RelayState::Invalid(without_path(&self.config, why)),
            state => state,
        };
        RelayView {
            revision,
            state,
            editable,
            stt,
            llm,
            previous: self.previous_ids(),
        }
    }

    fn parsed(
        &self,
        path: &Path,
        bytes: Vec<u8>,
    ) -> Result<(RelayConfig, RelayDocument), ConfigError> {
        let text = String::from_utf8(bytes)
            .map_err(|_| ConfigError(vec!["the file is not UTF-8".to_owned()]))?;
        Ok((
            RelayConfig::parse(path, &text)?,
            RelayDocument::parse(path, &text)?,
        ))
    }

    /// 직전 판이 없거나 틀리면(되돌리기가 거절한다) `None`.
    fn previous_ids(&self) -> Option<(Vec<String>, Vec<String>)> {
        let path = self.sibling(PREVIOUS_FILE);
        let bytes = read_if_any(&path).ok()??;
        let (config, _) = self.parsed(&path, bytes).ok()?;
        Some((
            config.stt.into_iter().map(|u| u.id).collect(),
            config.llm.into_iter().map(|u| u.id).collect(),
        ))
    }

    fn entry(
        &self,
        id: &str,
        mut settings: Map<String, Value>,
        reference: Option<&KeyRef>,
        place: &Place,
        status: UpstreamStatus,
    ) -> ViewEntry {
        let allow_cloud = settings.remove("allow_cloud") == Some(Value::Bool(true));
        settings.remove("id");
        settings.remove("api_key");
        let key = match reference {
            None => SavedKey::None,
            Some(KeyRef::File(file)) if self.in_key_folder(file) => SavedKey::Saved,
            Some(_) => SavedKey::Server,
        };
        ViewEntry {
            id: id.to_owned(),
            settings,
            allow_cloud,
            key,
            place: place.clone(),
            status,
        }
    }

    fn in_key_folder(&self, file: &Path) -> bool {
        let keys = std::fs::canonicalize(self.sibling(KEY_DIR));
        let parent = file.parent().map(std::fs::canonicalize);
        matches!((keys, parent), (Ok(keys), Some(Ok(parent))) if keys == parent)
    }
}

/// 도는 것 가운데 ID 와 자리가 같은 것의 상태. 파일만 고치고 다시 읽지 않았으면 확인하지 않은 것이다.
fn status_of(running: &Upstreams, id: &str, place: &Place, stt: bool) -> UpstreamStatus {
    let health = if stt {
        running
            .stt
            .iter()
            .find(|u| u.id == id && u.place == *place)
            .map(|u| u.health.get())
    } else {
        running
            .llm
            .iter()
            .find(|u| u.id == id && u.place == *place)
            .map(|u| u.health.get())
    };
    health.unwrap_or(UpstreamStatus::Unchecked)
}

fn cannot_read(path: &Path, error: io::Error) -> ConfigError {
    ConfigError(vec![format!("{}: cannot read: {error}", path.display())])
}
