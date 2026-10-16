-- 설정 DB 스키마 1판. 테이블과 열은 storage.md 「설정 DB」가 원본이다.
-- 행의 키는 D-09 자연 키이고(규칙 14의 예외), 공통 열 created_at·updated_at(UTC 밀리초)·device_id·deleted_at 은
-- 기록 DB와 같다. device_id 는 기록 DB `device` 의 ID 지만 다른 파일이라 외래 키를 걸지 않는다.
-- body·before·kinds 는 JSON 문자열이다. 모양은 talkloft-config 가 정하므로 여기서 검사하지 않는다.

CREATE TABLE settings_document (
    name        TEXT    NOT NULL PRIMARY KEY,
    device_id   TEXT    NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    deleted_at  INTEGER,
    body        TEXT    NOT NULL
) STRICT;

CREATE TABLE profile (
    id          TEXT    NOT NULL PRIMARY KEY,
    device_id   TEXT    NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    deleted_at  INTEGER,
    position    TEXT    NOT NULL,
    body        TEXT    NOT NULL
) STRICT;

CREATE TABLE vocabulary_term (
    term        TEXT    NOT NULL PRIMARY KEY,
    device_id   TEXT    NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    deleted_at  INTEGER,
    position    TEXT    NOT NULL
) STRICT;

CREATE TABLE replacement (
    match_text  TEXT    NOT NULL PRIMARY KEY,
    device_id   TEXT    NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    deleted_at  INTEGER,
    position    TEXT    NOT NULL,
    body        TEXT    NOT NULL
) STRICT;

-- 이 기기의 변경 기록. 동기화하지 않고 최근 50개만 남기며 오래된 행은 실제로 지우므로 deleted_at 을 두지 않는다.
-- updated_at 은 규칙 14 의 공통 열이라 두고, 행을 고치지 않으므로 늘 created_at 과 같다.
-- seq 는 넣은 순서(1부터)다. 목록 순서와 50개 넘는 행 지우기는 시각이 아니라 이것을 따른다 — 시계가 뒤로 가면
-- created_at·ULID 순서가 넣은 순서와 어긋난다. rowid 를 쓰지 않는 것은 VACUUM(백업의 VACUUM INTO 포함)이
-- INTEGER PRIMARY KEY 가 없는 테이블의 rowid 를 다시 매길 수 있어서다.
CREATE TABLE settings_change (
    id          TEXT    NOT NULL PRIMARY KEY,
    seq         INTEGER NOT NULL UNIQUE,
    device_id   TEXT    NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    source      TEXT    NOT NULL,
    kinds       TEXT    NOT NULL,
    before      TEXT    NOT NULL
) STRICT;
