-- 통합 서버 DB 6판: 계정의 한도(D-99 「한도는 계정마다 두고 기본은 없음」). 행이 없으면 한도가 없다. 0 은 「쓰지 못함」이다.
-- `kind` 의 이름과 단위는 db/limits.rs 가 정한다. 한도의 종류가 늘어도 스키마를 고치지 않게 여기서 가르지 않는다.
CREATE TABLE account_limit (
    account_id TEXT NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    value INTEGER NOT NULL CHECK (value >= 0),
    PRIMARY KEY (account_id, kind)
) STRICT;
