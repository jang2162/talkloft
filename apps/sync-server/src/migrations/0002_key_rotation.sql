-- 동기화 서버 DB 2판: 키 교체와 복구 초대(D-79, docs/guides/design/sync.md 「서버 저장소」).

-- 계정의 지금 동기화 키 판. 푸시는 이 판으로 잠근 봉투만 받는다.
ALTER TABLE account ADD COLUMN key_version INTEGER NOT NULL DEFAULT 1;
-- 지금 키 판의 확인 값(RotateKey.check). 1판(키를 바꾼 적이 없음)은 NULL. 키를 드러내지 않는다.
ALTER TABLE account ADD COLUMN key_check TEXT;
-- 마지막으로 키를 바꾼 때. 그 뒤에 해제한 기기 수를 기기 목록이 알린다. 바꾼 적이 없으면 NULL.
ALTER TABLE account ADD COLUMN key_changed_at INTEGER;

-- 복구 초대가 가리키는 기존 계정. 새 계정 초대는 NULL 이다. `account_id`(이 초대로 생긴 계정)와 뜻을 나눈다 —
-- 복구 초대는 계정을 만들지 않는다.
ALTER TABLE invite ADD COLUMN recover_account_id TEXT REFERENCES account (id) ON DELETE CASCADE;
