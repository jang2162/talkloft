//! `relay.yaml` 저장과 되돌리기(D-91 「릴레이 설정과 API 키」). 웹에서 넣은 키는 `keys/<ULID>` 파일 하나에 두고
//! YAML 에는 `file:` 참조만 쓴다. 저장은 끝까지 되거나, 두 YAML·키 폴더·도는 업스트림이 저장 전 그대로다.
//!
//! [`SaveError`] 의 까닭은 콘솔 응답에 그대로 나가므로 자리와 종류만 싣는다. 키 값, 키 참조의 이름·경로,
//! `relay.yaml` 의 경로는 싣지 않는다([`SaveError::Io`] 는 빼고 — 응답에 싣지 않고 로그에만 남긴다).

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use secrecy::{ExposeSecret, SecretString};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use talkloft_relay::Upstreams;
use talkloft_relay::config::{RelayConfig, RelayDocument, endpoint_of};
use talkloft_relay::keys::KeyRef;
use talkloft_relay_proto::UpstreamRole;
use tempfile::{NamedTempFile, TempPath};

use super::{RelayStore, places, prepare_private_dir, without_path};

pub(super) const PREVIOUS_FILE: &str = "relay.previous.yaml";
pub(super) const KEY_DIR: &str = "keys";
/// 콘솔이 `settings` 로 적을 수 없는 칸. `api_key` 를 받으면 서버의 아무 파일이나 밖으로 보내는 참조를 적을 수 있다.
const RESERVED: [&str; 3] = ["id", "api_key", "allow_cloud"];

/// 항목의 API 키를 어떻게 할지.
pub enum KeyChange {
    None,
    /// `previous_id` 항목의 키 참조를 잇는다. `type` 과 주소가 같을 때만 된다.
    Keep,
    Set(SecretString),
}

pub struct DraftEntry {
    pub id: String,
    /// 지금 파일의 같은 목록에서 이 항목이 이어받는 항목.
    pub previous_id: Option<String>,
    pub settings: Map<String, Value>,
    pub allow_cloud: bool,
    pub key: KeyChange,
}

pub struct Draft {
    /// 화면을 열 때의 [`RelayStore::revision`].
    pub revision: String,
    pub stt: Vec<DraftEntry>,
    pub llm: Vec<DraftEntry>,
}

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("relay.yaml changed since it was read")]
    Stale,
    #[error("relay.yaml is invalid; fix the file or restore the previous one")]
    NotEditable,
    #[error("enter the API key again: {}", .0.join(", "))]
    KeyRequired(Vec<String>),
    #[error("confirm that audio and text leave for: {}", .0.join(", "))]
    CloudNotConfirmed(Vec<String>),
    #[error("{}", .0.join("\n"))]
    Invalid(Vec<String>),
    /// 읽지 못한 키의 자리(`llm[0].api_key`)만 든다.
    #[error("cannot read the API key: {}", .0.join(", "))]
    MissingKeys(Vec<String>),
    #[error("there is no previous relay.yaml")]
    NoPrevious,
    #[error("cannot write the relay folder: {0}")]
    Io(#[from] io::Error),
}

/// 저장 순서의 단계. 시험이 한 곳에서 실패를 끼워 넣는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// n 번째 키 파일을 만든 뒤(내용을 쓰기 전).
    KeyFile(usize),
    StageCurrent,
    StagePrevious,
    MovePrevious,
    PlacePrevious,
    PlaceCurrent,
}

/// 키가 정해진 항목. `map` 에 `api_key` 는 아직 새 키가 아니다.
struct Planned {
    map: Map<String, Value>,
    new_key: Option<SecretString>,
}

/// 새로 쓴 키 파일. 저장이 끝나지 않으면 버릴 때 지운다.
#[derive(Default)]
struct NewKeys(Vec<PathBuf>);

impl Drop for NewKeys {
    fn drop(&mut self) {
        for path in &self.0 {
            if let Err(e) = std::fs::remove_file(path) {
                tracing::error!(error = %e, file = %path.display(), "cannot delete an unused key file");
            }
        }
    }
}

impl RelayStore {
    /// 지금 `relay.yaml` 의 판: 파일 바이트의 SHA-256, 없으면 `none`.
    pub fn revision(&self) -> String {
        match read_if_any(&self.config) {
            Ok(bytes) => revision_of(bytes.as_deref()),
            Err(_) => "unreadable".to_owned(),
        }
    }

    /// 검증하고 업스트림을 만들 수 있을 때만 파일을 바꾸고 곧바로 적용한다. 블로킹 일이고 tokio 런타임 안에서 부른다.
    pub fn save(&self, draft: Draft) -> Result<(), SaveError> {
        let _changing = self.lock();
        let current = self.current_at(&draft.revision)?;
        let before = self.document(current.as_deref())?;
        let (stt, llm) = plan(&before, draft.stt, draft.llm)?;
        check_cloud(&self.config, &stt, &llm)?;
        let mut new_keys = NewKeys::default();
        let mut written = 0;
        let document = RelayDocument {
            stt: self.write_keys(stt, &mut written, &mut new_keys)?,
            llm: self.write_keys(llm, &mut written, &mut new_keys)?,
        };
        let yaml = talkloft_config::settings::to_yaml(&document);
        let upstreams = build(&self.config, &yaml)?;
        // 쓴 글이 다르게 읽히면 검증한 것과 다른 설정이 남는다.
        if RelayDocument::parse(&self.config, &yaml).ok().as_ref() != Some(&document) {
            return Err(SaveError::Invalid(vec![
                "relay.yaml cannot be written with these values".to_owned(),
            ]));
        }
        // 같은 뜻을 다시 쓰면 직전 판이 지금 판의 사본이 되고, 앞 직전 판의 키까지 지워진다. 글자가 아니라 뜻으로
        // 견주어 손으로 쓴 파일의 주석도 남긴다.
        if current.is_some() && meaning(&before) == meaning(&document) {
            self.install(upstreams);
            return Ok(());
        }
        self.replace(yaml.as_bytes(), current.as_deref())?;
        new_keys.0.clear();
        self.install(upstreams);
        self.delete_unused_keys();
        Ok(())
    }

    /// 지금 판과 직전 판을 맞바꾼다. 지금 파일이 틀려도 되고, 그 파일은 직전 판으로 남는다.
    pub fn restore(&self, revision: &str) -> Result<(), SaveError> {
        let _changing = self.lock();
        let current = self.current_at(revision)?;
        let path = self.sibling(PREVIOUS_FILE);
        let previous = read_if_any(&path)?.ok_or(SaveError::NoPrevious)?;
        let text = std::str::from_utf8(&previous)
            .map_err(|_| SaveError::Invalid(vec!["the previous file is not UTF-8".to_owned()]))?;
        // 까닭이 고칠 파일을 가리키게 직전 판의 경로로 검증한다.
        let upstreams = build(&path, text)?;
        self.replace(&previous, current.as_deref())?;
        self.install(upstreams);
        self.delete_unused_keys();
        Ok(())
    }

    /// 저장하지 않은 항목을 시험할 때의 설정과 키. 키를 잇는 규칙은 저장과 같고 아무것도 쓰지 않는다.
    pub fn resolve_draft(
        &self,
        role: UpstreamRole,
        entry: DraftEntry,
    ) -> Result<(Map<String, Value>, Option<SecretString>), SaveError> {
        let _changing = self.lock();
        let before = if matches!(entry.key, KeyChange::Keep) {
            self.document(read_if_any(&self.config)?.as_deref())?
        } else {
            RelayDocument::default()
        };
        let (stt, llm) = match role {
            UpstreamRole::Stt => (vec![entry], Vec::new()),
            UpstreamRole::Llm => (Vec::new(), vec![entry]),
        };
        let (stt, llm) = plan(&before, stt, llm)?;
        let Some(Planned { mut map, new_key }) = stt.into_iter().chain(llm).next() else {
            return Err(SaveError::Invalid(Vec::new()));
        };
        let reference = map.remove("api_key");
        validate(&self.config, role, map.clone())?;
        let key = match (new_key, reference.as_ref().and_then(Value::as_str)) {
            (Some(key), _) => Some(key),
            (None, Some(reference)) => Some(
                KeyRef::parse(reference)
                    .map_err(|e| e.to_string())
                    .and_then(|r| r.resolve().map_err(|e| e.to_string()))
                    .map_err(|_| {
                        let name = match role {
                            UpstreamRole::Stt => "stt",
                            UpstreamRole::Llm => "llm",
                        };
                        SaveError::MissingKeys(vec![format!("{name}[0].api_key")])
                    })?,
            ),
            (None, None) => None,
        };
        Ok((map, key))
    }

    pub(super) fn sibling(&self, name: &str) -> PathBuf {
        self.config.with_file_name(name)
    }

    /// 지금 파일의 바이트. 화면이 본 판과 다르면 [`SaveError::Stale`].
    fn current_at(&self, revision: &str) -> Result<Option<Vec<u8>>, SaveError> {
        let current = read_if_any(&self.config)?;
        if revision_of(current.as_deref()) != revision {
            return Err(SaveError::Stale);
        }
        Ok(current)
    }

    /// 고쳐 쓸 문서. 틀린 파일은 빈 목록으로 덮지 않는다.
    fn document(&self, bytes: Option<&[u8]>) -> Result<RelayDocument, SaveError> {
        let Some(bytes) = bytes else {
            return Ok(RelayDocument::default());
        };
        let text = std::str::from_utf8(bytes).map_err(|_| SaveError::NotEditable)?;
        RelayConfig::parse(&self.config, text).map_err(|_| SaveError::NotEditable)?;
        RelayDocument::parse(&self.config, text).map_err(|_| SaveError::NotEditable)
    }

    fn write_keys(
        &self,
        entries: Vec<Planned>,
        written: &mut usize,
        new_keys: &mut NewKeys,
    ) -> Result<Vec<Map<String, Value>>, SaveError> {
        let mut maps = Vec::with_capacity(entries.len());
        for Planned { mut map, new_key } in entries {
            if let Some(key) = new_key {
                let reference = self.write_key(&key, *written, new_keys)?;
                *written += 1;
                map.insert("api_key".to_owned(), Value::String(reference));
            }
            maps.push(map);
        }
        Ok(maps)
    }

    /// 키 파일 하나를 쓰고 그 `file:` 참조를 낸다. 남이 읽을 수 있는 폴더에는 쓰지 않는다.
    fn write_key(
        &self,
        key: &SecretString,
        index: usize,
        new_keys: &mut NewKeys,
    ) -> io::Result<String> {
        let keys = self.sibling(KEY_DIR);
        if let Some(relay) = self.config.parent() {
            require_private(relay)?;
        }
        require_private(&keys)?;
        let path = std::fs::canonicalize(&keys)?.join(ulid::Ulid::generate().to_string());
        let reference = path
            .to_str()
            .map(|p| format!("file:{p}"))
            .ok_or_else(|| io::Error::other("the data folder path is not UTF-8"))?;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&path)?;
        new_keys.0.push(path);
        self.step(Step::KeyFile(index))?;
        file.write_all(key.expose_secret().as_bytes())?;
        file.sync_all()?;
        sync_dir(&keys);
        Ok(reference)
    }

    /// `relay.yaml` 을 `next` 로 바꾸고 `old` 를 직전 판으로 둔다. 실패하면 두 파일 모두 그대로다. `old` 가 없으면
    /// 직전 판을 건드리지 않는다.
    fn replace(&self, next: &[u8], old: Option<&[u8]>) -> io::Result<()> {
        let previous = self.sibling(PREVIOUS_FILE);
        // 내용은 모두 먼저 써 둔다. 디스크가 가득 차면 아무것도 옮기기 전에 끝난다.
        self.step(Step::StageCurrent)?;
        let next = stage(&self.config, next)?;
        let mut undo = None;
        if let Some(old) = old {
            self.step(Step::StagePrevious)?;
            let old = stage(&previous, old)?;
            self.step(Step::MovePrevious)?;
            let aside = set_aside(&previous)?;
            if let Err(e) = self
                .step(Step::PlacePrevious)
                .and_then(|()| old.persist(&previous).map_err(|e| e.error))
            {
                put_back(&previous, aside);
                return Err(e);
            }
            undo = Some(aside);
        }
        if let Err(e) = self
            .step(Step::PlaceCurrent)
            .and_then(|()| next.persist(&self.config).map_err(|e| e.error))
        {
            if let Some(aside) = undo {
                put_back(&previous, aside);
            }
            return Err(e);
        }
        if let Some(dir) = self.config.parent() {
            sync_dir(dir);
        }
        Ok(())
    }

    /// 두 파일이 쓰지 않는 키 파일을 지운다. 콘솔이 지은 이름(ULID)만 지우고, 한 파일이라도 읽히지 않으면 지우지 않는다.
    fn delete_unused_keys(&self) {
        let mut used = BTreeSet::<OsString>::new();
        for path in [self.config.clone(), self.sibling(PREVIOUS_FILE)] {
            let Ok(config) = RelayConfig::load(&path) else {
                return;
            };
            let references = config
                .stt
                .iter()
                .map(|u| &u.api_key)
                .chain(config.llm.iter().map(|u| &u.api_key));
            for reference in references {
                let Some(KeyRef::File(file)) = reference else {
                    continue;
                };
                // 상대 경로·옮긴 데이터 폴더는 이름으로, 심볼릭 링크는 따라간 이름으로 지킨다.
                used.extend(file.file_name().map(OsString::from));
                if let Ok(target) = std::fs::canonicalize(file) {
                    used.extend(target.file_name().map(OsString::from));
                }
            }
        }
        let Ok(entries) = std::fs::read_dir(self.sibling(KEY_DIR)) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let ours = name
                .to_str()
                .is_some_and(|n| ulid::Ulid::from_string(n).is_ok_and(|id| id.to_string() == n));
            if !ours || used.contains(&name) || entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            if let Err(e) = std::fs::remove_file(entry.path()) {
                tracing::error!(error = %e, file = %entry.path().display(), "cannot delete an unused key file");
            }
        }
    }

    fn step(&self, _step: Step) -> io::Result<()> {
        #[cfg(test)]
        if *self.fail_at.lock().unwrap() == Some(_step) {
            return Err(io::Error::other(format!("injected at {_step:?}")));
        }
        Ok(())
    }
}

/// 초안을 지금 문서에 대어 항목 맵으로. 새 키는 아직 쓰지 않는다.
fn plan(
    before: &RelayDocument,
    stt: Vec<DraftEntry>,
    llm: Vec<DraftEntry>,
) -> Result<(Vec<Planned>, Vec<Planned>), SaveError> {
    let mut invalid = Vec::new();
    let mut key_required = Vec::new();
    let mut taken = BTreeSet::new();
    let mut list = |role, name: &str, old: &[Map<String, Value>], drafts: Vec<DraftEntry>| {
        let mut planned = Vec::with_capacity(drafts.len());
        for (i, draft) in drafts.into_iter().enumerate() {
            let at = format!("{name}[{i}]");
            for reserved in RESERVED {
                if draft.settings.contains_key(reserved) {
                    invalid.push(format!("{at}.{reserved}: not a setting"));
                }
            }
            if let Some(previous) = &draft.previous_id
                && !taken.insert(previous.clone())
            {
                invalid.push(format!("{at}: another entry already continues that one"));
            }
            let mut map = draft.settings;
            map.insert("id".to_owned(), Value::String(draft.id));
            if draft.allow_cloud {
                map.insert("allow_cloud".to_owned(), Value::Bool(true));
            }
            let mut new_key = None;
            match draft.key {
                KeyChange::None => {}
                KeyChange::Set(key) => {
                    let value = key.expose_secret().trim();
                    // 헤더로 보낼 수 없는 글자(한글 입력 상태의 실수)가 섞이면 모든 요청이 실패한다.
                    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_graphic()) {
                        invalid.push(format!("{at}.api_key: empty or not visible ASCII"));
                    }
                    new_key = Some(SecretString::from(value));
                }
                KeyChange::Keep => {
                    let previous = draft.previous_id.as_deref().and_then(|id| {
                        old.iter()
                            .find(|m| m.get("id").and_then(Value::as_str) == Some(id))
                    });
                    // 키는 주소에 묶인다. 주소만 바꿔 저장한 키를 받아 내지 못하게 한다.
                    match previous.filter(|p| {
                        let to = endpoint_of(role, &map);
                        to.is_some() && endpoint_of(role, p) == to
                    }) {
                        Some(previous) => {
                            if let Some(reference) = previous.get("api_key") {
                                map.insert("api_key".to_owned(), reference.clone());
                            }
                        }
                        None => key_required.push(at),
                    }
                }
            }
            planned.push(Planned { map, new_key });
        }
        planned
    };
    let stt = list(UpstreamRole::Stt, "stt", &before.stt, stt);
    let llm = list(UpstreamRole::Llm, "llm", &before.llm, llm);
    if !invalid.is_empty() {
        Err(SaveError::Invalid(invalid))
    } else if !key_required.is_empty() {
        Err(SaveError::KeyRequired(key_required))
    } else {
        Ok((stt, llm))
    }
}

/// 적지 않은 것과 같은 값(`allow_cloud: false`, `api_key: null`)을 뺀 문서.
fn meaning(document: &RelayDocument) -> RelayDocument {
    let mut document = document.clone();
    for map in document.stt.iter_mut().chain(&mut document.llm) {
        if map.get("allow_cloud") == Some(&Value::Bool(false)) {
            map.remove("allow_cloud");
        }
        if map.get("api_key") == Some(&Value::Null) {
            map.remove("api_key");
        }
    }
    document
}

/// 키 없이 검증한다. 클라우드 확인을 빼고 보려고 `allow_cloud` 를 켠다.
fn validate(
    path: &Path,
    role: UpstreamRole,
    mut map: Map<String, Value>,
) -> Result<RelayConfig, SaveError> {
    map.insert("allow_cloud".to_owned(), Value::Bool(true));
    let mut document = RelayDocument::default();
    match role {
        UpstreamRole::Stt => document.stt.push(map),
        UpstreamRole::Llm => document.llm.push(map),
    }
    parse(path, &talkloft_config::settings::to_yaml(&document))
}

/// 확인하지 않은 클라우드 주소가 있으면 거절한다. 다른 검증 실패는 여기서 보지 않는다.
fn check_cloud(path: &Path, stt: &[Planned], llm: &[Planned]) -> Result<(), SaveError> {
    let mut unconfirmed = Vec::new();
    for (role, name, entries) in [
        (UpstreamRole::Stt, "stt", stt),
        (UpstreamRole::Llm, "llm", llm),
    ] {
        for (i, entry) in entries.iter().enumerate() {
            if entry.map.contains_key("allow_cloud") {
                continue;
            }
            let mut map = entry.map.clone();
            map.remove("api_key");
            let Ok(config) = validate(path, role, map) else {
                continue;
            };
            let cloud = config.stt.iter().any(|u| u.place.is_cloud())
                || config.llm.iter().any(|u| u.place.is_cloud());
            if cloud {
                unconfirmed.push(format!("{name}[{i}]"));
            }
        }
    }
    if unconfirmed.is_empty() {
        Ok(())
    } else {
        Err(SaveError::CloudNotConfirmed(unconfirmed))
    }
}

fn parse(path: &Path, text: &str) -> Result<RelayConfig, SaveError> {
    RelayConfig::parse(path, text).map_err(|e| SaveError::Invalid(without_path(path, e.0)))
}

/// 검증하고 업스트림을 만들어 본다(키를 모두 읽는다).
fn build(path: &Path, text: &str) -> Result<Upstreams, SaveError> {
    let config = parse(path, text)?;
    let missing = config.missing_keys();
    if !missing.is_empty() {
        return Err(SaveError::MissingKeys(places(missing)));
    }
    Upstreams::build(&config).map_err(|e| SaveError::Invalid(e.0))
}

pub(super) fn revision_of(bytes: Option<&[u8]>) -> String {
    match bytes {
        Some(bytes) => Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
        None => "none".to_owned(),
    }
}

pub(super) fn read_if_any(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// 0700 인 폴더여야 한다. 만들거나 바꿀 수 없으면 오류다.
fn require_private(dir: &Path) -> io::Result<()> {
    prepare_private_dir(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // 권한 바꾸기를 조용히 무시하는 파일 시스템이 있다.
        if std::fs::metadata(dir)?.permissions().mode() & 0o777 != 0o700 {
            return Err(io::Error::other("the folder cannot be made private"));
        }
    }
    Ok(())
}

/// `target` 옆의 임시 파일(0600)에 쓰고 디스크에 내린다. 바꿔치기하지 않고 버리면 지워진다.
fn stage(target: &Path, bytes: &[u8]) -> io::Result<NamedTempFile> {
    let mut file = NamedTempFile::new_in(parent_of(target)?)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    Ok(file)
}

/// 있는 파일을 임시 이름으로 치워 둔다. 돌려 놓기는 [`put_back`] 이고, 버리면 지워진다.
fn set_aside(path: &Path) -> io::Result<Option<TempPath>> {
    if !path.try_exists()? {
        return Ok(None);
    }
    let aside = NamedTempFile::new_in(parent_of(path)?)?.into_temp_path();
    std::fs::rename(path, &aside)?;
    Ok(Some(aside))
}

fn put_back(path: &Path, aside: Option<TempPath>) {
    let result = match aside {
        Some(aside) => aside.persist(path).map_err(|e| {
            // 지우면 직전 판을 잃는다. 임시 이름으로라도 남긴다.
            if let Err(kept) = e.path.keep() {
                tracing::error!(error = %kept.error, "cannot keep the previous relay.yaml");
            }
            e.error
        }),
        None => std::fs::remove_file(path),
    };
    if let Err(e) = result
        && e.kind() != io::ErrorKind::NotFound
    {
        tracing::error!(error = %e, file = %path.display(), "cannot put the previous file back");
    }
}

fn parent_of(path: &Path) -> io::Result<&Path> {
    path.parent()
        .ok_or_else(|| io::Error::other("no parent folder"))
}

/// 이름 바꾸기와 새 파일을 디스크에 내린다. 지원하지 않는 곳이 있어 실패는 넘어간다.
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    let _ = std::fs::File::open(dir).and_then(|f| f.sync_all());
    #[cfg(not(unix))]
    let _ = dir;
}

#[cfg(test)]
mod tests;
