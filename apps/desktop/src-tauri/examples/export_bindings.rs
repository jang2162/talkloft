//! `ui/src/bindings.ts` 를 다시 만든다. 명령·이벤트·그 타입을 바꿨으면 돌리고 함께 커밋한다(CI 가 같은지 본다).
//!
//! ```sh
//! cargo run -p talkloft-app --example export_bindings
//! ```

fn main() {
    let path = talkloft_app::BINDINGS_PATH;
    if let Err(error) = talkloft_app::export_bindings(path) {
        eprintln!("export_bindings: {error}");
        std::process::exit(1);
    }
    println!("{path}");
}
