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
