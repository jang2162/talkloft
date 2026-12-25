-- 통합 서버 DB 5판: 사용량(D-99, docs/guides/design/server.md 「사용량」). 계정·기기·날짜마다의 합계뿐이다. 요청이나 발화마다의
-- 행, 시각, 내용은 두지 않는다. `day` 는 UTC 의 `YYYY-MM-DD` 다. 기기는 계정을 옮기거나 다시 붙으므로 외래 키가 없다.

-- 이용량: 고객이 받은 것.
CREATE TABLE usage_day (
    account_id TEXT NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    device_id TEXT NOT NULL,
    day TEXT NOT NULL,
    utterances INTEGER NOT NULL DEFAULT 0,
    gateway_requests INTEGER NOT NULL DEFAULT 0,
    sync_requests INTEGER NOT NULL DEFAULT 0,
    audio_ms INTEGER NOT NULL DEFAULT 0,
    input_tokens INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    -- 업스트림이 토큰 수를 알리지 않아 어림한 값. 위의 두 칸과 섞지 않는다.
    estimated_input_tokens INTEGER NOT NULL DEFAULT 0,
    estimated_output_tokens INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (account_id, device_id, day)
) STRICT;
CREATE INDEX usage_day_by_day ON usage_day (day);

-- 원가: 업스트림을 부른 것. 실패와 버린 결과도 든다.
CREATE TABLE upstream_day (
    account_id TEXT NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    device_id TEXT NOT NULL,
    day TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('stt', 'llm')),
    upstream TEXT NOT NULL,
    model TEXT NOT NULL,
    calls INTEGER NOT NULL DEFAULT 0,
    failed_calls INTEGER NOT NULL DEFAULT 0,
    -- 요금이 매겨졌을 수 있지만 토큰 수를 모르는 호출(시간 초과, 취소 등).
    unknown_token_calls INTEGER NOT NULL DEFAULT 0,
    audio_ms INTEGER NOT NULL DEFAULT 0,
    input_tokens INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    estimated_input_tokens INTEGER NOT NULL DEFAULT 0,
    estimated_output_tokens INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (account_id, device_id, day, role, upstream, model)
) STRICT;
CREATE INDEX upstream_day_by_day ON upstream_day (day);
