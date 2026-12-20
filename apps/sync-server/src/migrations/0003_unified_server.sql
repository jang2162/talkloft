-- 통합 서버 DB 3판: 계정 이름·릴레이 허용, 기기 종류, 관리자 키(D-91 「계정과 기기」).

ALTER TABLE account ADD COLUMN name TEXT NOT NULL DEFAULT '';
-- 옮겨 온 계정은 꺼짐이다: 운영자의 클라우드 요금이 드는 길을 말없이 열지 않는다.
ALTER TABLE account ADD COLUMN relay_enabled INTEGER NOT NULL DEFAULT 0;
-- 이름이 없는 계정을 남기지 않는다: 그 계정을 만든 초대의 메모, 남는 것이 없으면 ID 앞 8자. 새 초대의 이름을 짓는
-- db.rs `invited_name` 과 같은 규칙이다 — 제어 문자는 공백으로, 앞뒤 공백을 빼고, 64자로 자른 뒤 끝 공백을 뺀다.
-- clean 은 제어 문자(1–31, 127–159)를 하나씩 바꾼다. NUL 은 replace 가 찾지 못하지만 메모(명령 인자)에 들 수 없다.
-- ws 는 제어 문자가 아닌 유니코드 공백이다: SQLite 의 trim 은 기본으로 U+0020 만 뺀다.
UPDATE account SET name = COALESCE(NULLIF((
  WITH RECURSIVE clean(s, c) AS (
    SELECT (SELECT i.note FROM invite i WHERE i.account_id = account.id ORDER BY i.used_at LIMIT 1), 1
    UNION ALL
    SELECT replace(s, char(c), ' '), CASE c WHEN 31 THEN 127 ELSE c + 1 END FROM clean WHERE c < 160
  )
  SELECT trim(substr(trim(s, ws), 1, 64), ws)
  FROM clean, (SELECT char(32, 160, 5760, 8192, 8193, 8194, 8195, 8196, 8197, 8198, 8199, 8200, 8201, 8202,
                           8232, 8233, 8239, 8287, 12288) AS ws)
  WHERE c = 160
), ''), substr(id, 1, 8));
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
