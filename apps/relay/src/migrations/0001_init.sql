-- 릴레이 토큰 DB 1판(docs/guides/design/relay.md 「릴레이 서버」). 릴레이에 남는 것은 이 표 하나다: 받아쓴 글·오디오·
-- 설정 묶음은 메모리에만 있다. 토큰은 SHA-256 해시만 둔다. 해제(`token revoke`)는 줄을 지운다 — 해시가 남지 않으므로
-- 해제한 토큰은 다시 맞지 않는다.

CREATE TABLE token (
    -- 관리자가 붙인 기기 이름. 요청 로그에 남는 것은 이 이름이다.
    name TEXT PRIMARY KEY,
    token_hash BLOB NOT NULL UNIQUE,
    created_at INTEGER NOT NULL,
    -- 마지막으로 인증된 때(분 단위로만 고쳐 쓴다). 쓰인 적 없으면 NULL.
    last_used_at INTEGER
) STRICT;
