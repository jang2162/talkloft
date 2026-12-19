//! 콘솔 화면(`ui/dist`)을 실행 파일에 넣는다(`src/admin/assets.rs` 가 만든 목록을 읽는다). 화면을 빌드하지 않아도
//! `cargo build`·`cargo test` 는 되고, `TALKLOFT_REQUIRE_UI=1`(이미지 빌드)이면 화면 없이는 실패한다.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=ui/dist");
    println!("cargo:rerun-if-env-changed=TALKLOFT_REQUIRE_UI");
    let dist = Path::new(&env::var("CARGO_MANIFEST_DIR").expect("cargo sets it")).join("ui/dist");
    let mut files = Vec::new();
    if dist.join("index.html").is_file() {
        collect(&dist, &dist, &mut files)?;
    } else if env::var("TALKLOFT_REQUIRE_UI").is_ok_and(|v| v == "1") {
        panic!(
            "TALKLOFT_REQUIRE_UI=1 but {}/index.html is missing",
            dist.display()
        );
    }
    files.sort();
    let mut list = String::from("&[\n");
    // 경로는 컴파일 때의 크레이트 폴더에서 잇는다. 절대 경로를 적으면 폴더를 옮긴 뒤 cargo 가 이 스크립트를 다시 돌리지
    // 않아 옛 자리를 찾는다.
    for url in files {
        writeln!(
            list,
            "    ({url:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/ui/dist\", {url:?}))),"
        )
        .expect("writing to a String");
    }
    list.push_str("]\n");
    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets it"));
    fs::write(out.join("ui_files.rs"), list)
}

/// `.` 으로 시작하는 파일(`.gitkeep`)은 화면이 아니다.
fn collect(root: &Path, dir: &Path, files: &mut Vec<String>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect(root, &path, files)?;
            continue;
        }
        let relative = path.strip_prefix(root).expect("inside the root");
        let url: Vec<_> = relative.iter().map(|part| part.to_string_lossy()).collect();
        files.push(format!("/{}", url.join("/")));
    }
    Ok(())
}
