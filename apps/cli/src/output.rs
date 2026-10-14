//! 표준 출력 쓰기. 읽는 쪽이 먼저 닫으면(`talkloft traces list | head`) 남은 출력을 버리고 성공으로 끝낸다.
//!
//! `println!` 은 쓰기가 실패하면 패닉해 종료 코드 101 과 패닉 문구를 남긴다. 출력을 다 읽지 않기로 한 것은
//! 읽는 쪽의 선택이라 오류로 보지 않는다.

use std::io::{self, Write};

/// `text` 를 그대로 쓴다(줄바꿈을 붙이지 않는다).
pub fn print(text: &str) -> io::Result<()> {
    write_quietly(&mut io::stdout().lock(), text)
}

fn write_quietly(out: &mut impl Write, text: &str) -> io::Result<()> {
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Failing(io::ErrorKind);

    impl Write for Failing {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(self.0.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn broken_pipe_is_success_other_errors_are_not() {
        assert!(write_quietly(&mut Failing(io::ErrorKind::BrokenPipe), "x").is_ok());
        assert!(write_quietly(&mut Failing(io::ErrorKind::PermissionDenied), "x").is_err());
        let mut buf = Vec::new();
        write_quietly(&mut buf, "가\n").unwrap();
        assert_eq!(buf, "가\n".as_bytes());
    }
}
