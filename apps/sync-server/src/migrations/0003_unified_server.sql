-- 통합 서버 DB 3판: 계정 이름·릴레이 허용, 기기 종류, 관리자 키(D-91 「계정과 기기」).

ALTER TABLE account ADD COLUMN name TEXT NOT NULL DEFAULT '';
-- 옮겨 온 계정은 꺼짐이다: 운영자의 클라우드 요금이 드는 길을 말없이 열지 않는다.
ALTER TABLE account ADD COLUMN relay_enabled INTEGER NOT NULL DEFAULT 0;
-- 이름이 없는 계정을 남기지 않는다: 그 계정을 만든 초대의 메모, 없으면 ID 앞 8자.
UPDATE account SET name = substr(COALESCE(
  (SELECT NULLIF(trim(i.note), '') FROM invite i WHERE i.account_id = account.id ORDER BY i.used_at LIMIT 1),
  substr(id, 1, 8)), 1, 64);
-- 'relay' 는 동기화 없이 릴레이만 쓰는 기기.
ALTER TABLE device ADD COLUMN access TEXT NOT NULL DEFAULT 'full' CHECK (access IN ('full', 'relay'));
-- 새 계정 초대로 생기는 계정에 옮겨 적을 값.
ALTER TABLE invite ADD COLUMN account_name TEXT NOT NULL DEFAULT '';
ALTER TABLE invite ADD COLUMN relay_enabled INTEGER NOT NULL DEFAULT 0;
-- 콘솔 관리자 키의 해시. 한 행이고 다시 만들면 덮는다.
CREATE TABLE admin_key (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    key_hash BLOB NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
