//! 모든 CLI 시험이 실행 파일을 샌드박스(`common/mod.rs`)로만 띄우는지 소스로 확인한다. 실제 환경으로 띄우면
//! 개발 머신의 데이터 폴더에 로그를 쓰고 오래된 로그를 지운다.

use std::fs;
use std::path::Path;

#[test]
fn only_the_sandbox_launches_the_binary() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut checked = 0;
    for entry in fs::read_dir(&tests).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "rs") || path.ends_with("sandbox.rs") {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        for forbidden in ["CARGO_BIN_EXE_talkloft", "Command::new"] {
            assert!(
                !source.contains(forbidden),
                "{} 가 `{forbidden}` 을 쓴다. 실행 파일은 common::Sandbox::command 로만 띄운다",
                path.display()
            );
        }
        checked += 1;
    }
    // eval·traces·diagnostics. 0 이면 아무것도 검사하지 않은 것이다.
    assert!(checked >= 3, "검사한 시험 파일 {checked}개");
    let common = fs::read_to_string(tests.join("common/mod.rs")).unwrap();
    assert!(common.contains("CARGO_BIN_EXE_talkloft") && common.contains(r#".env("HOME""#));
}
