-- 동기화 서버 DB 1판(docs/guides/design/sync.md 「서버 저장소」). 서버는 봉투를 열지 못한다: 행 내용·자연 키·동기화
-- 키는 여기에 없다. 토큰(기기 토큰·초대 코드·연결 토큰)은 SHA-256 해시만 둔다.

CREATE TABLE account (
    id TEXT PRIMARY KEY,
    created_at INTEGER NOT NULL,
    -- 이 계정에서 마지막으로 매긴 순번. 0 은 「아직 아무 봉투도 받지 않음」이다.
    last_seq INTEGER NOT NULL DEFAULT 0,
    -- 복구 암호문구로 감싼 동기화 키(WrappedKey JSON). 없으면 NULL.
    recovery_key TEXT
) STRICT;

CREATE TABLE device (
    account_id TEXT NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    -- 기기가 보낸 자기 ID(설정 DB 의 device_id).
    id TEXT NOT NULL,
    name TEXT NOT NULL,
    -- 해제하면 NULL 로 지운다(그 토큰은 다시 맞지 않는다).
    token_hash BLOB UNIQUE,
    connected_at INTEGER NOT NULL,
    last_seen_at INTEGER NOT NULL,
    revoked_at INTEGER,
    PRIMARY KEY (account_id, id)
) STRICT;

CREATE TABLE invite (
    id TEXT PRIMARY KEY,
    code_hash BLOB NOT NULL UNIQUE,
    note TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    used_at INTEGER,
    -- 이 초대로 생긴 계정.
    account_id TEXT REFERENCES account (id) ON DELETE SET NULL
) STRICT;

-- 쓰면 지운다(한 번). 지난 것은 새 토큰을 만들 때 함께 지운다.
CREATE TABLE link_token (
    token_hash BLOB PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    created_by TEXT NOT NULL,
    expires_at INTEGER NOT NULL
) STRICT;

-- 행(row_id)마다 마지막으로 받은 봉투 하나.
CREATE TABLE envelope (
    account_id TEXT NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    row_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    collection TEXT NOT NULL,
    key_version INTEGER NOT NULL,
    nonce TEXT NOT NULL,
    ciphertext TEXT NOT NULL,
    PRIMARY KEY (account_id, row_id)
) STRICT;

CREATE UNIQUE INDEX envelope_by_seq ON envelope (account_id, seq);
