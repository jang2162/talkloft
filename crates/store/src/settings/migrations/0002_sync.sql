-- 설정 DB 스키마 2판: 동기화 준비(D-71, sync.md 「설정 DB」).
--
-- updated_by 는 그 행을 마지막으로 쓴 기기다(device_id 는 처음 만든 기기이고 바꾸지 않는다). 충돌 규칙이
-- (updated_at, updated_by) 순서로 나중 값을 가린다. 1판의 행은 이 기기에서만 쓰였으므로 처음 만든 기기로 채운다.
-- STRICT 테이블에 NOT NULL 열을 더하려면 기본값이 있어야 해서 '' 를 두고 곧바로 채운다.
ALTER TABLE settings_document ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE profile ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE vocabulary_term ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE replacement ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
UPDATE settings_document SET updated_by = device_id;
UPDATE profile SET updated_by = device_id;
UPDATE vocabulary_term SET updated_by = device_id;
UPDATE replacement SET updated_by = device_id;

-- 아래 셋은 이 기기의 동기화 상태다. 동기화하지 않고, 「연결 끊기」가 통째로 지운다. 행을 실제로 지우므로
-- deleted_at 을 두지 않는다(settings_change 와 같은 규칙 14 의 예외).

-- 연결 하나(행은 많아야 하나). 서버 주소와 계정·기기 ID 만 둔다 — 기기 토큰과 동기화 키는 OS 보안 저장소에 있다.
-- pull_seq 는 마지막으로 받은(그리고 보류 때문에 다시 받을 필요가 없는) 서버 순번이다.
CREATE TABLE sync_state (
    id          INTEGER NOT NULL PRIMARY KEY CHECK (id = 1),
    server_url  TEXT    NOT NULL,
    account_id  TEXT    NOT NULL,
    device_id   TEXT    NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    pull_seq    INTEGER NOT NULL DEFAULT 0
) STRICT;

-- 행마다 서버와 마지막으로 맞춘 판. server_seq 는 서버가 그 행에 매긴 순번(푸시의 비교 후 교체 기준),
-- synced_updated_at·synced_updated_by 는 그때의 판이다. 로컬 행의 (updated_at, updated_by) 가 이것과 다르면
-- 올리지 못한 변경이다 — 쓰기 경로가 따로 표시하지 않아도 된다.
CREATE TABLE sync_row (
    collection        TEXT    NOT NULL,
    key               TEXT    NOT NULL,
    server_seq        INTEGER NOT NULL,
    synced_updated_at INTEGER NOT NULL,
    synced_updated_by TEXT    NOT NULL,
    PRIMARY KEY (collection, key)
) STRICT;

-- 몫마다 켜짐·꺼짐과 보류. 행이 없는 몫은 D-71 「처음 켰을 때」 기본값을 따른다.
-- held_reason 은 talkloft-sync 가 정하는 보류 사유(JSON), held_from_seq 는 보류된 받은 행 중 가장 작은 순번이다.
CREATE TABLE sync_scope (
    scope         TEXT    NOT NULL PRIMARY KEY,
    enabled       INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    held_reason   TEXT,
    held_from_seq INTEGER,
    updated_at    INTEGER NOT NULL
) STRICT;
