-- 스키마 1판. 열 목록은 storage.md 와 playground.md 「저장소 변경 (D-10 확장)」이 원본이다.
-- 모든 테이블에 id·device_id·created_at·updated_at·deleted_at 을 둔다(규칙 14). 시각은 UTC 밀리초.
-- 열거형 열에 CHECK 를 걸지 않는다. SQLite 는 CHECK 를 바꾸려면 테이블을 다시 만들어야 해서
-- 값 하나를 더할 때마다 마이그레이션이 무거워진다. 값 검사는 store 의 Rust 열거형이 한다.

CREATE TABLE device (
    id          TEXT    NOT NULL PRIMARY KEY,
    device_id   TEXT    NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    deleted_at  INTEGER,
    name        TEXT    NOT NULL
) STRICT;

CREATE TABLE prompt_version (
    id            TEXT    NOT NULL PRIMARY KEY, -- 조립된 system 프롬프트의 해시
    device_id     TEXT    NOT NULL REFERENCES device (id),
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL,
    deleted_at    INTEGER,
    base_version  TEXT    NOT NULL,
    system_text   TEXT    NOT NULL,
    layers_json   TEXT    NOT NULL,
    source        TEXT    NOT NULL
) STRICT;

CREATE TABLE utterance (
    id                    TEXT    NOT NULL PRIMARY KEY,
    device_id             TEXT    NOT NULL REFERENCES device (id),
    created_at            INTEGER NOT NULL,
    updated_at            INTEGER NOT NULL,
    deleted_at            INTEGER,
    app_id                TEXT,
    profile_id            TEXT,
    language              TEXT,
    raw_text              TEXT,
    replaced_text         TEXT,
    final_text            TEXT,
    status                TEXT    NOT NULL,
    stt_provider          TEXT,
    stt_model             TEXT,
    llm_provider          TEXT,
    llm_model             TEXT,
    llm_skipped_reason    TEXT,
    input_device          TEXT,
    mode                  TEXT,
    selected_text         TEXT,
    selected_text_len     INTEGER,
    selected_text_hash    TEXT,
    selection_source      TEXT,
    selection_editable    INTEGER,
    output_mode           TEXT,
    preview_ms            INTEGER,
    preview_edit_count    INTEGER,
    audio_ms              INTEGER,
    latency_ms            INTEGER,
    stt_tail_ms           INTEGER,
    llm_ms                INTEGER,
    chunk_count           INTEGER,
    llm_input_tokens      INTEGER,
    llm_output_tokens     INTEGER,
    chunks_json           TEXT,
    stt_params_json       TEXT,
    dictionary_hits_json  TEXT,
    llm_attempts_json     TEXT,
    prompt_version_id     TEXT    REFERENCES prompt_version (id),
    fewshot_ids           TEXT,
    llm_params_json       TEXT,
    llm_raw_output        TEXT,
    guard_json            TEXT,
    tone_shift            TEXT,
    ending_changes        INTEGER,
    audio_path            TEXT
) STRICT;

CREATE INDEX utterance_created_at ON utterance (created_at);
CREATE INDEX utterance_profile_created_at ON utterance (profile_id, created_at);
CREATE INDEX utterance_app_created_at ON utterance (app_id, created_at);

CREATE TABLE correction (
    id              TEXT    NOT NULL PRIMARY KEY,
    utterance_id    TEXT    NOT NULL REFERENCES utterance (id),
    device_id       TEXT    NOT NULL REFERENCES device (id),
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    deleted_at      INTEGER,
    corrected_text  TEXT    NOT NULL,
    source          TEXT    NOT NULL,
    edit_ops_json   TEXT,
    use_as_example  INTEGER NOT NULL DEFAULT 0
) STRICT;

-- 설계에 없는 인덱스. 「발화의 최신 수정」 조회(storage.md 「`correction`」)가 발화마다 돈다.
CREATE INDEX correction_utterance_created_at ON correction (utterance_id, created_at);

CREATE TABLE prompt_proposal (
    id            TEXT    NOT NULL PRIMARY KEY,
    device_id     TEXT    NOT NULL REFERENCES device (id),
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL,
    deleted_at    INTEGER,
    patch_json    TEXT    NOT NULL,
    preview_json  TEXT,
    status        TEXT    NOT NULL
) STRICT;
