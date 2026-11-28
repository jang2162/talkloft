use std::path::Path;
use std::time::{Duration, SystemTime};

use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, ToSql, params};
use rusqlite_migration::Migrations;
use ulid::Ulid;

use crate::error::{Error, Result};
use crate::records::{
    Correction, Device, NewCorrection, NewPromptProposal, NewPromptVersion, NewUtterance,
    PromptProposal, PromptVersion, Utterance, UtteranceFields,
};
use crate::schema::{MIGRATIONS, SCHEMA_VERSION};
use crate::types::{
    CorrectionId, DeviceId, PromptVersionId, ProposalId, ProposalStatus, SensitiveText, UnixMillis,
    UtteranceId, UtteranceStatus, next_ulid,
};
use crate::upgrade::{backup_before_upgrade, user_version};

/// 앱이 쓰는 동안 CLI(`talkloft traces`)가 같은 파일을 읽는다(D-17). WAL 이라 읽기는 막히지 않지만
/// 쓰기끼리는 잠금을 기다려야 하므로, 곧바로 `SQLITE_BUSY` 로 실패하지 않게 기다릴 시간을 준다.
// rusqlite 0.40 의 `Connection::open` 도 같은 5초를 기본으로 걸지만, 라이브러리 기본값이 바뀌어도
// 이 값이 유지되도록 직접 건다(`busy_timeout_is_set_on_every_open`).
pub(crate) const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// [`Store::gone_utterances`] 의 결과.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GoneUtterances {
    /// 톰스톤인 발화.
    pub deleted: std::collections::HashSet<UtteranceId>,
    /// 행이 없는 발화(아직 기록하지 않았거나, 보존 기간 정리로 실제로 지웠다).
    pub missing: std::collections::HashSet<UtteranceId>,
}

/// 기록 DB(`data/talkloft.db`) 연결 하나.
///
/// 읽기·쓰기는 모두 블로킹이다. core 는 이 값을 한 작업 스레드에 두거나 `Mutex` 로 감싸
/// `spawn_blocking` 안에서 부른다.
pub struct Store {
    pub(crate) conn: Connection,
}

impl Store {
    /// 파일을 열고(없으면 만들고) WAL 로 바꾼 뒤 마이그레이션을 끝까지 돌린다. 판이 낮으면 올리기 전에
    /// `<파일>.bak-<이전 판>` 으로 백업하고, 백업에 실패하면 올리지 않고 오류를 돌려준다.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_with(path.as_ref(), &MIGRATIONS, SCHEMA_VERSION)
    }

    /// [`Self::open`] 의 마이그레이션 목록을 바꿔 끼울 수 있는 꼴. 시험이 판 올리기를 흉내 낼 때 쓴다.
    pub(crate) fn open_with(path: &Path, migrations: &Migrations<'_>, latest: u32) -> Result<Self> {
        let conn = Connection::open(path)?;
        // WAL 전환은 쓰기 잠금을 잡는다. 앱과 CLI 가 새 파일을 동시에 처음 열 때 뒤에 연 쪽이
        // 곧바로 SQLITE_BUSY 로 실패하지 않도록 대기 시간을 전환보다 먼저 건다.
        conn.busy_timeout(BUSY_TIMEOUT)?;
        let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(Error::JournalMode(mode));
        }
        // 판 0은 방금 만든 빈 DB라 백업할 것이 없다. 더 새 판은 마이그레이션이 거부한다(아래 `to_latest`).
        let found = user_version(&conn)?;
        if found > 0 && found < latest {
            backup_before_upgrade(&conn, path, found)?;
        }
        Self::init(conn, migrations)
    }

    /// 이미 있는 파일을 읽기 전용으로 연다. `talkloft traces` 처럼 기록을 보기만 하는 쪽이 쓴다(D-17).
    ///
    /// 파일을 만들지 않고, WAL 전환·마이그레이션도 하지 않는다. 앱이 쓰는 중이어도 WAL 이라 읽을 수 있다.
    /// `user_version` 이 이 판의 [`SCHEMA_VERSION`] 과 다르면 열지 않는다 — 더 새 판은 열 뜻이 바뀌었을 수
    /// 있고([`Error::SchemaTooNew`]), 옛 판은 열이 모자란다([`Error::SchemaTooOld`]).
    /// 돌려준 [`ReadOnlyStore`] 에는 쓰기 메서드가 없다.
    pub fn open_read_only(path: impl AsRef<Path>) -> Result<ReadOnlyStore> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        Self::open_existing_for(path.as_ref(), flags).map(ReadOnlyStore)
    }

    /// 플레이그라운드의 제안·적용(`talkloft prompt propose`·`apply`·`rollback`)이 여는 기록 DB. 읽기 전용 열기와 같이
    /// 파일을 만들지 않고 WAL 전환·마이그레이션도 하지 않으며 판이 다르면 열지 않는다(CLI 는 판을 올리지 않는다).
    /// 돌려준 [`PlaygroundStore`] 의 쓰기 메서드는 제안(`prompt_proposal`)과 프롬프트 버전뿐이다 — 발화·수정 기록에
    /// 쓸 길이 타입에 없다.
    pub fn open_for_playground(path: impl AsRef<Path>) -> Result<PlaygroundStore> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let store = Self::open_existing_for(path.as_ref(), flags)?;
        // 파일이 쓰기 금지면 SQLite 는 오류 없이 읽기 전용으로 연다. 쓸 때(LLM 호출을 마친 뒤)가 아니라 여기서 알린다.
        if store.conn.is_readonly(rusqlite::MAIN_DB)? {
            return Err(Error::Sqlite(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_READONLY),
                Some("the history database is read-only".to_owned()),
            )));
        }
        // SQLite 는 연결마다 외래 키 검사가 꺼진 채로 시작한다(`device_id` 가 `device` 를 가리킨다).
        store.conn.pragma_update(None, "foreign_keys", true)?;
        Ok(PlaygroundStore(ReadOnlyStore(store)))
    }

    pub(crate) fn open_existing_for(path: &Path, flags: OpenFlags) -> Result<Self> {
        let conn = Connection::open_with_flags(path, flags)?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        let store = Self { conn };
        let found = store.schema_version()?;
        if found > SCHEMA_VERSION {
            return Err(Error::SchemaTooNew {
                found,
                supported: SCHEMA_VERSION,
            });
        }
        if found < SCHEMA_VERSION {
            return Err(Error::SchemaTooOld {
                found,
                supported: SCHEMA_VERSION,
            });
        }
        Ok(store)
    }

    /// 시험용 메모리 DB. 메모리 DB는 WAL 을 쓸 수 없어 `journal_mode` 가 `memory` 다.
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        Self::init(conn, &MIGRATIONS)
    }

    fn init(mut conn: Connection, migrations: &Migrations<'_>) -> Result<Self> {
        // SQLite 는 연결마다 외래 키 검사가 꺼진 채로 시작한다.
        conn.pragma_update(None, "foreign_keys", true)?;
        migrations.to_latest(&mut conn)?;
        Ok(Self { conn })
    }

    /// `PRAGMA user_version`.
    pub fn schema_version(&self) -> Result<u32> {
        user_version(&self.conn)
    }

    fn next_id(&self) -> Result<(Ulid, UnixMillis)> {
        let now = SystemTime::now();
        let id = next_ulid(now).ok_or(Error::IdOverflow)?;
        Ok((id, UnixMillis::from_system_time(now)))
    }

    // --- device ---

    /// 이 기기 행을 새로 만든다(첫 실행 때 한 번). 이 기기의 ID를 기억해 두는 것은 부르는 쪽 몫이다.
    pub fn register_device(&self, name: &str) -> Result<Device> {
        let (ulid, now) = self.next_id()?;
        let id = DeviceId::from_ulid(ulid);
        let device = Device {
            id,
            device_id: id,
            created_at: now,
            updated_at: now,
            deleted_at: None,
            name: name.to_owned(),
        };
        self.conn.execute(
            "INSERT INTO device (id, device_id, created_at, updated_at, deleted_at, name) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                device.id,
                device.device_id,
                device.created_at,
                device.updated_at,
                device.deleted_at,
                device.name
            ],
        )?;
        Ok(device)
    }

    pub fn get_device(&self, id: &DeviceId) -> Result<Option<Device>> {
        Ok(self
            .conn
            .query_row(
                "SELECT * FROM device WHERE id = ?1 AND deleted_at IS NULL",
                [id],
                device_from_row,
            )
            .optional()?)
    }

    /// 부르는 쪽이 기억해 둔 ID 로 이 기기 행을 다시 만든다. DB 를 지우고 새로 만들었거나 행이 톰스톤이
    /// 된 경우다 — 기기 ID 가 바뀌면 2단계 동기화에서 같은 기기가 둘로 보이므로 새 ID 를 만들지 않는다.
    /// 살아 있는 행이 이미 있으면 그대로 돌려준다. 톰스톤이면 되살리고 `created_at` 은 그대로 둔다.
    pub fn restore_device(&self, id: DeviceId, name: &str) -> Result<Device> {
        if let Some(device) = self.get_device(&id)? {
            return Ok(device);
        }
        let now = UnixMillis::now();
        Ok(self.conn.query_row(
            "INSERT INTO device (id, device_id, created_at, updated_at, deleted_at, name) \
             VALUES (?1, ?1, ?2, ?2, NULL, ?3) \
             ON CONFLICT (id) DO UPDATE SET \
             deleted_at = NULL, updated_at = MAX(excluded.updated_at, device.updated_at + 1), \
             name = excluded.name \
             RETURNING *",
            params![id, now, name],
            device_from_row,
        )?)
    }

    // --- utterance ---

    /// 발화 기록 하나를 쓴다. `created_at`·`updated_at` 은 지금 시각이다.
    pub fn insert_utterance(&self, new: &NewUtterance) -> Result<Utterance> {
        let now = UnixMillis::now();
        let utterance = Utterance {
            id: new.id,
            device_id: new.device_id,
            created_at: now,
            updated_at: now,
            deleted_at: None,
            fields: new.fields.clone(),
        };
        let f = &utterance.fields;
        // 열 이름과 값을 한 줄에 짝지어 두어 순서가 어긋날 수 없게 한다.
        let columns: [(&str, &dyn ToSql); 46] = [
            ("id", &utterance.id),
            ("device_id", &utterance.device_id),
            ("created_at", &utterance.created_at),
            ("updated_at", &utterance.updated_at),
            ("deleted_at", &utterance.deleted_at),
            ("app_id", &f.app_id),
            ("profile_id", &f.profile_id),
            ("language", &f.language),
            ("raw_text", &f.raw_text),
            ("replaced_text", &f.replaced_text),
            ("final_text", &f.final_text),
            ("status", &f.status),
            ("stt_provider", &f.stt_provider),
            ("stt_model", &f.stt_model),
            ("llm_provider", &f.llm_provider),
            ("llm_model", &f.llm_model),
            ("llm_skipped_reason", &f.llm_skipped_reason),
            ("input_device", &f.input_device),
            ("mode", &f.mode),
            ("selected_text", &f.selected_text),
            ("selected_text_len", &f.selected_text_len),
            ("selected_text_hash", &f.selected_text_hash),
            ("selection_source", &f.selection_source),
            ("selection_editable", &f.selection_editable),
            ("output_mode", &f.output_mode),
            ("preview_ms", &f.preview_ms),
            ("preview_edit_count", &f.preview_edit_count),
            ("audio_ms", &f.audio_ms),
            ("latency_ms", &f.latency_ms),
            ("stt_tail_ms", &f.stt_tail_ms),
            ("llm_ms", &f.llm_ms),
            ("chunk_count", &f.chunk_count),
            ("llm_input_tokens", &f.llm_input_tokens),
            ("llm_output_tokens", &f.llm_output_tokens),
            ("chunks_json", &f.chunks_json),
            ("stt_params_json", &f.stt_params_json),
            ("dictionary_hits_json", &f.dictionary_hits_json),
            ("llm_attempts_json", &f.llm_attempts_json),
            ("prompt_version_id", &f.prompt_version_id),
            ("fewshot_ids", &f.fewshot_ids),
            ("llm_params_json", &f.llm_params_json),
            ("llm_raw_output", &f.llm_raw_output),
            ("guard_json", &f.guard_json),
            ("tone_shift", &f.tone_shift),
            ("ending_changes", &f.ending_changes),
            ("audio_path", &f.audio_path),
        ];
        let names: Vec<&str> = columns.iter().map(|(name, _)| *name).collect();
        let placeholders: Vec<String> = (1..=columns.len()).map(|i| format!("?{i}")).collect();
        let sql = format!(
            "INSERT INTO utterance ({}) VALUES ({})",
            names.join(", "),
            placeholders.join(", ")
        );
        let values: Vec<&dyn ToSql> = columns.iter().map(|(_, value)| *value).collect();
        self.conn.prepare_cached(&sql)?.execute(values.as_slice())?;
        Ok(utterance)
    }

    /// 톰스톤이 아닌 발화 하나.
    pub fn get_utterance(&self, id: &UtteranceId) -> Result<Option<Utterance>> {
        Ok(self
            .conn
            .query_row(
                "SELECT * FROM utterance WHERE id = ?1 AND deleted_at IS NULL",
                [id],
                utterance_from_row,
            )
            .optional()?)
    }

    /// 기록 화면의 최근 발화 목록. 새것부터, 톰스톤 제외.
    pub fn recent_utterances(&self, limit: u32) -> Result<Vec<Utterance>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT * FROM utterance WHERE deleted_at IS NULL \
             ORDER BY created_at DESC, id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit], utterance_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 이 프로필(`None` 이면 프로필 없음)로 선택 텍스트를 LLM 에 보낸 발화(맥락 방식 `dictate_with_context` 나 명령 방식
    /// `command`, LLM 제공자가 결과를 냄)가 있는가. API 제공자에 처음 보낼 때 한 번 알리는 데 쓴다(D-20 「표시와 제어」).
    pub fn has_context_utterance(&self, profile_id: Option<&str>) -> Result<bool> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM utterance WHERE deleted_at IS NULL AND profile_id IS ?1 \
             AND mode IN ('dictate_with_context', 'command') AND llm_provider IS NOT NULL)",
        )?;
        Ok(stmt.query_row(params![profile_id], |row| row.get(0))?)
    }

    /// `ids` 중 기록을 지운(톰스톤) 발화와 행이 없는 발화. 최근 오디오 보관(D-17)이 기록을 지운 발화의 오디오를
    /// 찾는 데 쓴다.
    pub fn gone_utterances(&self, ids: &[UtteranceId]) -> Result<GoneUtterances> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT deleted_at IS NOT NULL FROM utterance WHERE id = ?1")?;
        let mut gone = GoneUtterances::default();
        for id in ids {
            match stmt
                .query_row([id], |row| row.get::<_, bool>(0))
                .optional()?
            {
                Some(true) => {
                    gone.deleted.insert(*id);
                }
                Some(false) => {}
                None => {
                    gone.missing.insert(*id);
                }
            }
        }
        Ok(gone)
    }

    /// 기록한 뒤에 알게 된 입력 결과로 `status` 를 바꾼다(D-72 `report_insert`: Android 는 처리가 끝난 때 기록하고, 앱이
    /// `commitText` 결과를 나중에 알린다). 지금 상태가 `from` 인 지우지 않은 행만 바꾸고 `updated_at` 을 고친다. 바꿨으면
    /// `true`, 없거나 이미 다른 상태면 `false` — 같은 알림이 두 번 와도 두 번째는 아무것도 하지 않는다.
    ///
    /// 고친 시각은 `max(지금, 그 행의 updated_at + 1)` 이다(D-71 「시계가 틀린 기기 대책」). 기록 동기화(작업 D)는 판을
    /// 시각으로 견주므로 시계가 뒤로 간 기기의 새 판이 옛 판에 지지 않게 한다.
    pub fn update_utterance_status(
        &self,
        id: &UtteranceId,
        from: UtteranceStatus,
        to: UtteranceStatus,
    ) -> Result<bool> {
        let changed = self
            .conn
            .prepare_cached(
                "UPDATE utterance SET status = ?1, updated_at = MAX(?2, updated_at + 1) \
                 WHERE id = ?3 AND status = ?4 AND deleted_at IS NULL",
            )?
            .execute(params![to, UnixMillis::now(), id, from])?;
        Ok(changed > 0)
    }

    /// 기록한 뒤에 닫힌 미리보기의 결과(Android 미리보기 띠, D-75 「입력」): `status` 를 바꾸며 `preview_ms`·
    /// `preview_edit_count` 를 함께 쓴다. 고르는 행과 고친 시각은 [`Store::update_utterance_status`] 와 같다.
    pub fn update_utterance_preview(
        &self,
        id: &UtteranceId,
        from: UtteranceStatus,
        to: UtteranceStatus,
        preview_ms: i64,
        edit_count: i64,
    ) -> Result<bool> {
        let changed = self
            .conn
            .prepare_cached(
                "UPDATE utterance SET status = ?1, preview_ms = ?2, preview_edit_count = ?3, \
                 updated_at = MAX(?4, updated_at + 1) \
                 WHERE id = ?5 AND status = ?6 AND deleted_at IS NULL",
            )?
            .execute(params![
                to,
                preview_ms,
                edit_count,
                UnixMillis::now(),
                id,
                from
            ])?;
        Ok(changed > 0)
    }

    /// 톰스톤으로 지운다. 지운 행이 있으면 `true`, 없거나 이미 지웠으면 `false`.
    pub fn delete_utterance(&self, id: &UtteranceId) -> Result<bool> {
        self.tombstone("utterance", id)
    }

    // --- correction ---

    /// 수정 행을 추가한다. 수정은 추가 전용이고 가장 최근 행이 유효하다.
    pub fn add_correction(&self, new: &NewCorrection) -> Result<Correction> {
        let (ulid, now) = self.next_id()?;
        let c = Correction {
            id: CorrectionId::from_ulid(ulid),
            utterance_id: new.utterance_id,
            device_id: new.device_id,
            created_at: now,
            updated_at: now,
            deleted_at: None,
            corrected_text: new.corrected_text.clone(),
            source: new.source,
            edit_ops_json: new.edit_ops_json.clone(),
            use_as_example: new.use_as_example,
        };
        self.conn.execute(
            "INSERT INTO correction (id, utterance_id, device_id, created_at, updated_at, \
             deleted_at, corrected_text, source, edit_ops_json, use_as_example) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                c.id,
                c.utterance_id,
                c.device_id,
                c.created_at,
                c.updated_at,
                c.deleted_at,
                c.corrected_text,
                c.source,
                c.edit_ops_json,
                c.use_as_example
            ],
        )?;
        Ok(c)
    }

    /// 발화의 유효한 수정(톰스톤이 아닌 것 중 가장 최근 행).
    pub fn latest_correction(&self, utterance_id: &UtteranceId) -> Result<Option<Correction>> {
        Ok(self
            .conn
            .query_row(
                "SELECT * FROM correction WHERE utterance_id = ?1 AND deleted_at IS NULL \
                 ORDER BY created_at DESC, id DESC LIMIT 1",
                [utterance_id],
                correction_from_row,
            )
            .optional()?)
    }

    pub fn delete_correction(&self, id: &CorrectionId) -> Result<bool> {
        self.tombstone("correction", id)
    }

    // --- prompt_version ---

    /// 프롬프트 버전을 저장한다. 같은 해시가 이미 있으면 새로 쓰지 않고 있는 행을 돌려준다.
    pub fn save_prompt_version(&self, new: &NewPromptVersion) -> Result<PromptVersion> {
        let now = UnixMillis::now();
        self.conn.execute(
            "INSERT INTO prompt_version (id, device_id, created_at, updated_at, deleted_at, \
             base_version, system_text, layers_json, source) \
             VALUES (?1, ?2, ?3, ?3, NULL, ?4, ?5, ?6, ?7) \
             ON CONFLICT (id) DO NOTHING",
            params![
                new.id,
                new.device_id,
                now,
                new.base_version,
                new.system_text,
                new.layers_json,
                new.source
            ],
        )?;
        // 톰스톤인 같은 해시도 그대로 돌려준다. 트레이스가 가리키는 버전은 내용이 같기 때문이다.
        Ok(self.conn.query_row(
            "SELECT * FROM prompt_version WHERE id = ?1",
            [&new.id],
            prompt_version_from_row,
        )?)
    }

    pub fn get_prompt_version(&self, id: &PromptVersionId) -> Result<Option<PromptVersion>> {
        Ok(self
            .conn
            .query_row(
                "SELECT * FROM prompt_version WHERE id = ?1 AND deleted_at IS NULL",
                [id],
                prompt_version_from_row,
            )
            .optional()?)
    }

    // --- prompt_proposal ---

    pub fn insert_prompt_proposal(&self, new: &NewPromptProposal) -> Result<PromptProposal> {
        let (ulid, now) = self.next_id()?;
        let p = PromptProposal {
            id: ProposalId::from_ulid(ulid),
            device_id: new.device_id,
            created_at: now,
            updated_at: now,
            deleted_at: None,
            patch_json: new.patch_json.clone(),
            preview_json: new.preview_json.clone(),
            status: new.status,
        };
        self.conn.execute(
            "INSERT INTO prompt_proposal (id, device_id, created_at, updated_at, deleted_at, \
             patch_json, preview_json, status) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                p.id,
                p.device_id,
                p.created_at,
                p.updated_at,
                p.deleted_at,
                p.patch_json,
                p.preview_json,
                p.status
            ],
        )?;
        Ok(p)
    }

    pub fn get_prompt_proposal(&self, id: &ProposalId) -> Result<Option<PromptProposal>> {
        Ok(self
            .conn
            .query_row(
                "SELECT * FROM prompt_proposal WHERE id = ?1 AND deleted_at IS NULL",
                [id],
                proposal_from_row,
            )
            .optional()?)
    }

    /// 제안을 적용했다고 표시한다: 상태를 `applied` 로, `preview_json` 을 적용 기록을 더한 값으로. 열린(`open`) 제안만
    /// 바꾼다. 바꿨으면 `true`.
    pub fn mark_prompt_proposal_applied(
        &self,
        id: &ProposalId,
        preview_json: &SensitiveText,
    ) -> Result<bool> {
        let now = UnixMillis::now();
        let changed = self.conn.execute(
            "UPDATE prompt_proposal SET status = ?1, preview_json = ?2, updated_at = ?3 \
             WHERE id = ?4 AND status = ?5 AND deleted_at IS NULL",
            params![
                ProposalStatus::Applied,
                preview_json,
                now,
                id,
                ProposalStatus::Open
            ],
        )?;
        Ok(changed > 0)
    }

    /// 적용한(`applied`) 제안, 만든 순서로 새것부터.
    pub fn applied_prompt_proposals(&self, limit: u32) -> Result<Vec<PromptProposal>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT * FROM prompt_proposal WHERE status = ?1 AND deleted_at IS NULL \
             ORDER BY created_at DESC, id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![ProposalStatus::Applied, limit], proposal_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 프롬프트 버전, 처음 저장한 순서로 새것부터.
    pub fn recent_prompt_versions(&self, limit: u32) -> Result<Vec<PromptVersion>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT * FROM prompt_version WHERE deleted_at IS NULL \
             ORDER BY created_at DESC, id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit], prompt_version_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // `table` 은 이 파일 안의 상수만 넘긴다. 바깥 입력을 SQL 에 이어 붙이지 않는다. 지운 시각은 위
    // `update_utterance_status` 와 같이 `max(지금, updated_at + 1)` 이다.
    fn tombstone(&self, table: &'static str, id: &dyn ToSql) -> Result<bool> {
        let now = UnixMillis::now();
        let sql = format!(
            "UPDATE {table} SET deleted_at = MAX(?1, updated_at + 1), \
             updated_at = MAX(?1, updated_at + 1) \
             WHERE id = ?2 AND deleted_at IS NULL"
        );
        let changed = self.conn.prepare_cached(&sql)?.execute(params![now, id])?;
        Ok(changed > 0)
    }
}

/// [`Store::open_read_only`] 로 연 기록 DB. 읽기 메서드만 옮겨 둔다.
///
/// 기록 DB 의 쓰기 메서드는 `&self` 라 설정 DB 의 [`ReadOnlySettingsStore`](crate::ReadOnlySettingsStore) 처럼
/// `Deref` 만 두는 방법으로는 막히지 않는다. 그래서 [`Store`] 를 감싸고 읽기만 내놓는다. 읽기 전용 연결에 쓰다가
/// 실행 중에 실패하는 대신 컴파일이 막는다.
///
/// ```compile_fail
/// # fn f(path: &std::path::Path) {
/// let store = talkloft_store::Store::open_read_only(path).unwrap();
/// let _ = store.register_device("x");
/// # }
/// ```
///
/// 같은 코드가 [`Store::open`] 으로 연 값에서는 컴파일된다:
///
/// ```no_run
/// # fn f(path: &std::path::Path) {
/// let store = talkloft_store::Store::open(path).unwrap();
/// let _ = store.register_device("x");
/// # }
/// ```
pub struct ReadOnlyStore(pub(crate) Store);

impl ReadOnlyStore {
    pub fn schema_version(&self) -> Result<u32> {
        self.0.schema_version()
    }

    pub fn get_device(&self, id: &DeviceId) -> Result<Option<Device>> {
        self.0.get_device(id)
    }

    pub fn get_utterance(&self, id: &UtteranceId) -> Result<Option<Utterance>> {
        self.0.get_utterance(id)
    }

    pub fn recent_utterances(&self, limit: u32) -> Result<Vec<Utterance>> {
        self.0.recent_utterances(limit)
    }

    pub fn latest_correction(&self, utterance_id: &UtteranceId) -> Result<Option<Correction>> {
        self.0.latest_correction(utterance_id)
    }

    pub fn get_prompt_version(&self, id: &PromptVersionId) -> Result<Option<PromptVersion>> {
        self.0.get_prompt_version(id)
    }

    pub fn get_prompt_proposal(&self, id: &ProposalId) -> Result<Option<PromptProposal>> {
        self.0.get_prompt_proposal(id)
    }

    pub fn applied_prompt_proposals(&self, limit: u32) -> Result<Vec<PromptProposal>> {
        self.0.applied_prompt_proposals(limit)
    }

    pub fn recent_prompt_versions(&self, limit: u32) -> Result<Vec<PromptVersion>> {
        self.0.recent_prompt_versions(limit)
    }
}

/// [`Store::open_for_playground`] 로 연 기록 DB. 읽기는 [`ReadOnlyStore`] 와 같고, 쓰기는 플레이그라운드의 제안과
/// 프롬프트 버전뿐이다(playground.md 「저장소 변경」). 발화·수정 기록·기기 행에 쓰는 메서드는 없다.
///
/// ```compile_fail
/// # fn f(path: &std::path::Path) {
/// let store = talkloft_store::Store::open_for_playground(path).unwrap();
/// let _ = store.register_device("x");
/// # }
/// ```
pub struct PlaygroundStore(ReadOnlyStore);

impl PlaygroundStore {
    /// 읽기 메서드.
    pub fn read(&self) -> &ReadOnlyStore {
        &self.0
    }

    /// 아무 상태·미리보기의 행도 넣는다. 플레이그라운드는 이것을 직접 부르지 않고 runtime
    /// `playground::record_proposal`(회귀 확인 결과만 받아 열린 제안으로 넣는다)을 지난다.
    pub fn insert_prompt_proposal(&self, new: &NewPromptProposal) -> Result<PromptProposal> {
        self.0.0.insert_prompt_proposal(new)
    }

    pub fn mark_prompt_proposal_applied(
        &self,
        id: &ProposalId,
        preview_json: &SensitiveText,
    ) -> Result<bool> {
        self.0.0.mark_prompt_proposal_applied(id, preview_json)
    }

    pub fn save_prompt_version(&self, new: &NewPromptVersion) -> Result<PromptVersion> {
        self.0.0.save_prompt_version(new)
    }
}

pub(crate) fn utterance_from_row(row: &Row<'_>) -> rusqlite::Result<Utterance> {
    Ok(Utterance {
        id: row.get("id")?,
        device_id: row.get("device_id")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        deleted_at: row.get("deleted_at")?,
        fields: UtteranceFields {
            app_id: row.get("app_id")?,
            profile_id: row.get("profile_id")?,
            language: row.get("language")?,
            raw_text: row.get("raw_text")?,
            replaced_text: row.get("replaced_text")?,
            final_text: row.get("final_text")?,
            status: row.get("status")?,
            stt_provider: row.get("stt_provider")?,
            stt_model: row.get("stt_model")?,
            llm_provider: row.get("llm_provider")?,
            llm_model: row.get("llm_model")?,
            llm_skipped_reason: row.get("llm_skipped_reason")?,
            input_device: row.get("input_device")?,
            mode: row.get("mode")?,
            selected_text: row.get("selected_text")?,
            selected_text_len: row.get("selected_text_len")?,
            selected_text_hash: row.get("selected_text_hash")?,
            selection_source: row.get("selection_source")?,
            selection_editable: row.get("selection_editable")?,
            output_mode: row.get("output_mode")?,
            preview_ms: row.get("preview_ms")?,
            preview_edit_count: row.get("preview_edit_count")?,
            audio_ms: row.get("audio_ms")?,
            latency_ms: row.get("latency_ms")?,
            stt_tail_ms: row.get("stt_tail_ms")?,
            llm_ms: row.get("llm_ms")?,
            chunk_count: row.get("chunk_count")?,
            llm_input_tokens: row.get("llm_input_tokens")?,
            llm_output_tokens: row.get("llm_output_tokens")?,
            chunks_json: row.get("chunks_json")?,
            stt_params_json: row.get("stt_params_json")?,
            dictionary_hits_json: row.get("dictionary_hits_json")?,
            llm_attempts_json: row.get("llm_attempts_json")?,
            prompt_version_id: row.get("prompt_version_id")?,
            fewshot_ids: row.get("fewshot_ids")?,
            llm_params_json: row.get("llm_params_json")?,
            llm_raw_output: row.get("llm_raw_output")?,
            guard_json: row.get("guard_json")?,
            tone_shift: row.get("tone_shift")?,
            ending_changes: row.get("ending_changes")?,
            audio_path: row.get("audio_path")?,
        },
    })
}

fn correction_from_row(row: &Row<'_>) -> rusqlite::Result<Correction> {
    Ok(Correction {
        id: row.get("id")?,
        utterance_id: row.get("utterance_id")?,
        device_id: row.get("device_id")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        deleted_at: row.get("deleted_at")?,
        corrected_text: row.get("corrected_text")?,
        source: row.get("source")?,
        edit_ops_json: row.get("edit_ops_json")?,
        use_as_example: row.get("use_as_example")?,
    })
}

fn proposal_from_row(row: &Row<'_>) -> rusqlite::Result<PromptProposal> {
    Ok(PromptProposal {
        id: row.get("id")?,
        device_id: row.get("device_id")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        deleted_at: row.get("deleted_at")?,
        patch_json: row.get("patch_json")?,
        preview_json: row.get("preview_json")?,
        status: row.get("status")?,
    })
}

fn prompt_version_from_row(row: &Row<'_>) -> rusqlite::Result<PromptVersion> {
    Ok(PromptVersion {
        id: row.get("id")?,
        device_id: row.get("device_id")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        deleted_at: row.get("deleted_at")?,
        base_version: row.get("base_version")?,
        system_text: row.get("system_text")?,
        layers_json: row.get("layers_json")?,
        source: row.get("source")?,
    })
}

fn device_from_row(row: &Row<'_>) -> rusqlite::Result<Device> {
    Ok(Device {
        id: row.get("id")?,
        device_id: row.get("device_id")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        deleted_at: row.get("deleted_at")?,
        name: row.get("name")?,
    })
}
