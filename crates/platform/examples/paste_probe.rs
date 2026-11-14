//! 수동 확인용(구현 안내 「수동 확인 목록 (작업 8)」): 몇 초 뒤 앞에 있는 앱에 텍스트를 넣고
//! 영수증·Enter·클립보드 복원 결과를 출력한다. 사람의 클립보드와 키보드를 쓰므로 자동 시험에서
//! 돌리지 않는다.
//!
//! ```sh
//! cargo run -p talkloft-platform --example paste_probe -- [--fixed-delay] [--enter] [--switch] [텍스트]
//! ```
//!
//! - 실행 뒤 3초 안에 붙여넣을 앱의 입력 칸을 누른다.
//! - `--switch`: 시작 앱을 기록한 뒤 3초를 더 준다. 그 사이 다른 앱으로 옮기면 클립보드에만 남아야 한다.
//!
//! macOS의 약속 클립보드는 메인 런 루프가 돌아야 영수증이 온다. 그래서 메인 스레드가 런 루프를
//! 돌리며 [`MainThread`]로 넘어온 작업을 실행하고, 붙여넣기는 작업 스레드에서 부른다(앱과 같은 구조).

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use talkloft_config::profiles::{FocusChange, Restore};
use talkloft_platform::{
    FocusProbe, InsertOptions, InsertOutcome, MainThread, MainThreadError, PasteOptions, Paster,
    SystemFocus, TextInserter,
};

type Task = Box<dyn FnOnce() + Send + 'static>;

struct MainQueue(Mutex<Sender<Task>>);

impl MainThread for MainQueue {
    fn run(&self, task: Task) -> Result<(), MainThreadError> {
        self.0
            .lock()
            .map_err(|e| MainThreadError(e.to_string()))?
            .send(task)
            .map_err(|e| MainThreadError(e.to_string()))
    }
}

fn main() {
    let mut fixed_delay = false;
    let mut press_enter = false;
    let mut switch = false;
    let mut words = Vec::new();
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--fixed-delay" => fixed_delay = true,
            "--enter" => press_enter = true,
            "--switch" => switch = true,
            _ => words.push(arg),
        }
    }
    let text = if words.is_empty() {
        "talkloft paste_probe: 붙여넣기 영수증 확인".to_owned()
    } else {
        words.join(" ")
    };
    let options = InsertOptions {
        paste: PasteOptions {
            press_enter,
            restore: if fixed_delay {
                Restore::FixedDelay
            } else {
                Restore::Receipt
            },
            ..PasteOptions::default()
        },
        on_focus_change: FocusChange::Clipboard,
        hold_keys: false,
    };

    let (tx, rx) = mpsc::channel::<Task>();
    let main_thread: Arc<dyn MainThread> = Arc::new(MainQueue(Mutex::new(tx)));
    let worker = thread::spawn(move || {
        println!("3초 안에 붙여넣을 앱의 입력 칸을 누르세요.");
        thread::sleep(Duration::from_secs(3));
        let started = match SystemFocus.focused_app() {
            Ok(app) => app,
            Err(e) => return println!("포커스 앱을 읽지 못함: {e}"),
        };
        println!("시작 앱: {:?} (pid {:?})", started.app_id, started.pid);
        if switch {
            println!("3초 안에 다른 앱으로 옮기세요(클립보드에만 남아야 함).");
            thread::sleep(Duration::from_secs(3));
        }
        let inserter = TextInserter::new(SystemFocus, Paster::new(main_thread));
        match inserter.insert(&text, &started, &options, Arc::new(|| false)) {
            Ok(InsertOutcome::Pasted(in_flight)) => {
                println!("붙여넣기 키 보냄. 정산 대기…");
                println!("정산: {:?}", in_flight.wait());
            }
            Ok(InsertOutcome::ClipboardOnly(reason)) => println!("클립보드에만 남김: {reason:?}"),
            Ok(InsertOutcome::Cancelled) => println!("취소됨"),
            Err(e) => println!("실패: {e}"),
        }
    });

    pump_main_thread(&rx, &worker);
    let _ = worker.join();
}

fn pump_main_thread(tasks: &Receiver<Task>, worker: &thread::JoinHandle<()>) {
    while !worker.is_finished() {
        while let Ok(task) = tasks.try_recv() {
            task();
        }
        run_loop_for(Duration::from_millis(10));
    }
    // 정산 작업이 워커 종료 직후에 도착할 수 있다.
    while let Ok(task) = tasks.try_recv() {
        task();
    }
}

#[cfg(target_os = "macos")]
fn run_loop_for(duration: Duration) {
    use core_foundation::runloop::{kCFRunLoopDefaultMode, CFRunLoop};
    // SAFETY: kCFRunLoopDefaultMode is a CoreFoundation constant.
    CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, duration, false);
}

#[cfg(not(target_os = "macos"))]
fn run_loop_for(duration: Duration) {
    thread::sleep(duration);
}
