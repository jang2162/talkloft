-- 설정 DB 스키마 3판: 받아쓰기 언어 팩(D-76, storage.md 「설정 DB」).
--
-- 사전 몫의 문서 행 `language`(받아쓰기 언어 고르기)는 settings_document 의 새 이름일 뿐이라 테이블을 바꾸지 않는다. 그래도
-- 판을 올리는 것은 2판 앱이 이 행을 「모르는 문서 몫」으로 읽어 설정 전체를 읽지 못함으로 보는 대신 「더 새 판」으로 알아보게
-- 하고, 동기화 봉투의 schema 판으로 2판 기기가 받은 language 행을 보류하게 하려는 것이다.
--
-- language_pack 은 파일로 가져온 팩의 본문이다(D-76 작업 C 가 쓴다). id 는 팩 id(BCP 47), body 는 pack.yaml 을 읽은 값의
-- JSON 이다. 동기화하지 않으므로 updated_by 가 없다. 앱 내장 팩은 여기에 없다(실행 파일에 있다).
CREATE TABLE language_pack (
    id          TEXT    NOT NULL PRIMARY KEY,
    device_id   TEXT    NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    deleted_at  INTEGER,
    revision    INTEGER NOT NULL,
    body        TEXT    NOT NULL
) STRICT;

-- settings_upgrade 는 판을 올린 뒤 앱이 한 번 할 일이다(storage.md 「설정 DB」). 행 이름은 store 가 뜻을 모르는 글자다.
-- 끝내면 실제로 지운다(규칙 14 의 예외, sync_state 와 같다). 동기화하지 않는다.
--
-- phase1_dictionary: 1단계 처음 사전 항목 중 사용자가 지우거나 match 를 바꾼 것을 언어 문서의 hide 로 적는다(D-76 「기존 사용자」). 그
-- 항목이 한국어 팩(바탕 칸)에서 되살아나지 않게 하려는 것이다. 행이 하나라도 있던 DB(1·2판에서 쓰던 DB)에만 남긴다 —
-- 새로 만드는 DB 는 이 마이그레이션 때 비어 있고, 처음 값을 넣기 전에 죽은 2판 DB 도 비어 있어 새 사용자와 같다.
-- 지운 것과 처음부터 없던 것은 이 판 올림 때만 가를 수 있어 앱이 그 일을 끝낼 때까지 이 행이 기억한다.
CREATE TABLE settings_upgrade (
    step        TEXT    NOT NULL PRIMARY KEY
) STRICT;

INSERT INTO settings_upgrade (step)
SELECT 'phase1_dictionary'
WHERE EXISTS (SELECT 1 FROM settings_document)
   OR EXISTS (SELECT 1 FROM profile)
   OR EXISTS (SELECT 1 FROM vocabulary_term)
   OR EXISTS (SELECT 1 FROM replacement)
   OR EXISTS (SELECT 1 FROM settings_change);
