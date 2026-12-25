-- 통합 서버 DB 4판: 계정이 속한 조직(D-99 「계정은 조직에 속한다」).

-- 조직 기능이 나오기 전에는 모두 기본 조직이다. 조직 테이블은 없다(조직의 원본은 관리 서버, D-100). 기본값은 앞 판의
-- 서버가 이 열을 모른 채 계정을 만들 수 있게 남긴다.
ALTER TABLE account ADD COLUMN org_id TEXT NOT NULL DEFAULT '00000000-0000-7000-8000-000000000001';
CREATE INDEX account_by_org ON account (org_id, id);
