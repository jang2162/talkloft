-- 통합 서버 DB 7판: 계정의 저장량(D-99 「한도」). 봉투의 행 이름·논스·암호문의 글자 수를 합친다(모두 ASCII).
--
-- 트리거로 센다. 앞 판의 서버로 되돌려 도는 동안에도 DB 가 스스로 맞춘다. 서버가 세면 그 사이의 푸시가 빠진다.
ALTER TABLE account ADD COLUMN storage_bytes INTEGER NOT NULL DEFAULT 0;
-- 한도를 넘은 동안 지우기 표시와 다시 봉하기로 늘어난 양(db.rs `check_storage`). 한도 안으로 돌아오면 0 이다.
ALTER TABLE account ADD COLUMN storage_grace INTEGER NOT NULL DEFAULT 0;
UPDATE account SET storage_bytes = (
    SELECT COALESCE(sum(length(e.row_id) + length(e.nonce) + length(e.ciphertext)), 0)
    FROM envelope e WHERE e.account_id = account.id
);
CREATE TRIGGER envelope_added AFTER INSERT ON envelope BEGIN
    UPDATE account SET storage_bytes = storage_bytes
        + length(NEW.row_id) + length(NEW.nonce) + length(NEW.ciphertext)
    WHERE id = NEW.account_id;
END;
CREATE TRIGGER envelope_removed AFTER DELETE ON envelope BEGIN
    UPDATE account SET storage_bytes = storage_bytes
        - length(OLD.row_id) - length(OLD.nonce) - length(OLD.ciphertext)
    WHERE id = OLD.account_id;
END;
CREATE TRIGGER envelope_replaced AFTER UPDATE ON envelope BEGIN
    UPDATE account SET storage_bytes = storage_bytes
        + length(NEW.row_id) + length(NEW.nonce) + length(NEW.ciphertext)
        - length(OLD.row_id) - length(OLD.nonce) - length(OLD.ciphertext)
    WHERE id = NEW.account_id;
END;
