//! `talkloft models` (models.md 「CLI」). `--json` 출력은 기계용이라 표준 출력에는 JSON 만 쓰고, 진행
//! 표시와 안내는 표준 오류로 보낸다(구현 안내 규칙 13).

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::Subcommand;
use serde::Serialize;
use talkloft_engine::catalog::{Catalog, CatalogModel, ModelFile, Recommended};
use talkloft_engine::models::{
    DownloadEvent, DownloadOptions, LocalState, ModelStore, VerifyOutcome,
};

#[derive(Subcommand)]
pub enum ModelsCommand {
    /// 카탈로그와 받은 상태, 크기
    List {
        #[arg(long)]
        json: bool,
    },
    /// 받기와 검증. 끊긴 받기는 이어받는다
    Download {
        /// 카탈로그 모델 ID (예: whisper-small)
        id: String,
        /// 양자화. 생략하면 모델의 기본값(Q8_0)
        #[arg(long)]
        quant: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// 받은 파일의 sha256 다시 확인
    Verify {
        /// 생략하면 받은 모델 전부
        id: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

pub fn run(command: ModelsCommand) -> Result<()> {
    let store = ModelStore::new(talkloft_runtime::paths::data_dir().context(
        "이 OS 의 데이터 폴더가 정해져 있지 않거나 환경 변수가 비어 있다(config.md 「위치」)",
    )?);
    match command {
        ModelsCommand::List { json } => list(&store, json),
        ModelsCommand::Download { id, quant, json } => {
            download(&store, &id, quant.as_deref(), json)
        }
        ModelsCommand::Verify { id, json } => verify(&store, id.as_deref(), json),
    }
}

#[derive(Serialize)]
struct ListOutput<'a> {
    models_dir: PathBuf,
    models: Vec<ListModel<'a>>,
}

#[derive(Serialize)]
struct ListModel<'a> {
    id: &'a str,
    name: &'a str,
    repo: &'a str,
    revision: &'a str,
    license: &'a str,
    recommended: Option<Recommended>,
    default_quant: &'a str,
    files: Vec<ListFile<'a>>,
}

#[derive(Serialize)]
struct ListFile<'a> {
    quant: &'a str,
    filename: &'a str,
    size_bytes: u64,
    sha256: &'a str,
    /// `missing`, `partial`(받다 멈춤), `unverified`(검증 기록 없음) 또는 `downloaded`.
    state: &'static str,
    local_bytes: u64,
}

fn state(store: &ModelStore, model: &CatalogModel, file: &ModelFile) -> (&'static str, u64) {
    match store.local_state(model, file) {
        LocalState::Missing => ("missing", 0),
        LocalState::Partial { bytes } => ("partial", bytes),
        LocalState::Present {
            bytes,
            verified: true,
        } => ("downloaded", bytes),
        // 파일은 있지만 지금 카탈로그와 맞는 검증 기록이 없다. `talkloft models verify` 가 필요하다.
        LocalState::Present {
            bytes,
            verified: false,
        } => ("unverified", bytes),
    }
}

fn list(store: &ModelStore, json: bool) -> Result<()> {
    let catalog = Catalog::builtin();
    let output = ListOutput {
        models_dir: store.models_dir().to_path_buf(),
        models: catalog
            .models
            .iter()
            .map(|model| ListModel {
                id: &model.id,
                name: &model.name,
                repo: &model.repo,
                revision: &model.revision,
                license: &model.license,
                recommended: model.recommended,
                default_quant: &model.default_quant,
                files: model
                    .files
                    .iter()
                    .map(|file| {
                        let (state, local_bytes) = state(store, model, file);
                        ListFile {
                            quant: &file.quant,
                            filename: &file.filename,
                            size_bytes: file.size_bytes,
                            sha256: &file.sha256,
                            state,
                            local_bytes,
                        }
                    })
                    .collect(),
            })
            .collect(),
    };
    if json {
        return print_json(&output);
    }
    println!("모델 폴더: {}", output.models_dir.display());
    for model in &output.models {
        println!("\n{} ({}, {})", model.id, model.name, model.license);
        for file in &model.files {
            let default = if file.quant == model.default_quant {
                " (기본)"
            } else {
                ""
            };
            let state = match file.state {
                "downloaded" => "받음".to_string(),
                "partial" => format!("받다 멈춤 {}", human_bytes(file.local_bytes)),
                "unverified" => "검증 필요(talkloft models verify)".to_string(),
                _ => "-".to_string(),
            };
            println!(
                "  {:<8} {:>9}  {}{}",
                file.quant,
                human_bytes(file.size_bytes),
                state,
                default
            );
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct DownloadOutput<'a> {
    id: &'a str,
    quant: &'a str,
    path: PathBuf,
    size_bytes: u64,
    sha256: String,
    already_present: bool,
    resumed_from: u64,
    elapsed_ms: u128,
}

fn find<'a>(id: &str) -> Result<&'a CatalogModel> {
    let catalog = Catalog::builtin();
    catalog.model(id).with_context(|| {
        let ids: Vec<_> = catalog.models.iter().map(|m| m.id.as_str()).collect();
        format!("unknown model {id:?} (catalog: {})", ids.join(", "))
    })
}

fn download(store: &ModelStore, id: &str, quant: Option<&str>, json: bool) -> Result<()> {
    let model = find(id)?;
    let Some(file) = model.file(quant) else {
        let available: Vec<_> = model.quants().collect();
        bail!(
            "{id} has no {} file (available: {})",
            quant.unwrap_or_default(),
            available.join(", ")
        );
    };
    let started = Instant::now();
    let mut progress = Progress::new();
    // TODO(config): 설정 `models.mirrors` 는 talkloft-config 가 들어오면 runtime 을 거쳐 넘긴다.
    let result = store.download(model, file, &DownloadOptions::default(), &mut |event| {
        progress.show(&event)
    });
    progress.finish();
    let done = result.with_context(|| format!("downloading {id} {}", file.quant))?;
    let elapsed = started.elapsed();
    if json {
        return print_json(&DownloadOutput {
            id: &model.id,
            quant: &file.quant,
            path: done.path,
            size_bytes: done.size_bytes,
            sha256: done.sha256,
            already_present: done.already_present,
            resumed_from: done.resumed_from,
            elapsed_ms: elapsed.as_millis(),
        });
    }
    if done.already_present {
        println!(
            "이미 받아 둔 파일이 검증을 통과했습니다: {}",
            done.path.display()
        );
    } else {
        println!(
            "받고 검증했습니다: {} ({}, {:.1}초)",
            done.path.display(),
            human_bytes(done.size_bytes),
            elapsed.as_secs_f64()
        );
    }
    Ok(())
}

#[derive(Serialize)]
struct VerifyOutput {
    results: Vec<VerifyResult>,
}

#[derive(Serialize)]
struct VerifyResult {
    id: String,
    quant: String,
    path: PathBuf,
    /// `ok`, `missing` 또는 `mismatch`.
    status: &'static str,
    reason: Option<String>,
}

fn verify(store: &ModelStore, id: Option<&str>, json: bool) -> Result<()> {
    let models: Vec<&CatalogModel> = match id {
        Some(id) => vec![find(id)?],
        None => Catalog::builtin().models.iter().collect(),
    };
    let mut results = Vec::new();
    for model in models {
        let present: Vec<&ModelFile> = model
            .files
            .iter()
            .filter(|file| matches!(store.local_state(model, file), LocalState::Present { .. }))
            .collect();
        // 이름을 준 모델이 하나도 없으면 기본 양자화를 「없음」으로 알린다. 이름이 없으면 받은 것만.
        let files = match (present.is_empty(), id.is_some()) {
            (true, true) => vec![model.file(None).expect("default quant exists")],
            _ => present,
        };
        for file in files {
            if !json {
                eprintln!("확인 중: {} {}", model.id, file.quant);
            }
            let (status, reason) = match store.verify(model, file)? {
                VerifyOutcome::Ok => ("ok", None),
                VerifyOutcome::Missing => ("missing", None),
                VerifyOutcome::Mismatch { reason } => ("mismatch", Some(reason)),
            };
            results.push(VerifyResult {
                id: model.id.clone(),
                quant: file.quant.clone(),
                path: store.file_path(model, file),
                status,
                reason,
            });
        }
    }
    let failed = results.iter().any(|r| r.status != "ok");
    if json {
        print_json(&VerifyOutput { results })?;
    } else if results.is_empty() {
        println!("받은 모델이 없습니다.");
    } else {
        for r in &results {
            match &r.reason {
                Some(reason) => println!("{} {}: {} ({reason})", r.id, r.quant, r.status),
                None => println!("{} {}: {}", r.id, r.quant, r.status),
            }
        }
    }
    if failed {
        bail!("verification failed");
    }
    Ok(())
}

/// 읽는 쪽이 먼저 닫아도 성공으로 끝낸다(`crate::output`).
fn print_json(value: &impl Serialize) -> Result<()> {
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    crate::output::print(&text)?;
    Ok(())
}

fn human_bytes(bytes: u64) -> String {
    const MB: f64 = 1_000_000.0;
    if bytes as f64 >= 1000.0 * MB {
        format!("{:.2} GB", bytes as f64 / (1000.0 * MB))
    } else {
        format!("{:.0} MB", bytes as f64 / MB)
    }
}

/// 표준 오류에 진행률을 보인다. 터미널이면 한 줄을 고쳐 쓰고, 아니면 10% 마다 한 줄.
struct Progress {
    tty: bool,
    last: Instant,
    last_percent: u64,
    drawn: bool,
}

impl Progress {
    fn new() -> Self {
        Self {
            tty: std::io::stderr().is_terminal(),
            last: Instant::now() - Duration::from_secs(1),
            last_percent: 0,
            drawn: false,
        }
    }

    fn show(&mut self, event: &DownloadEvent) {
        let mut err = std::io::stderr().lock();
        match event {
            DownloadEvent::Started {
                url,
                total,
                resumed_from,
            } => {
                self.end_line(&mut err);
                if *resumed_from > 0 {
                    let _ = writeln!(
                        err,
                        "이어받기: {} / {} ({url})",
                        human_bytes(*resumed_from),
                        human_bytes(*total)
                    );
                } else {
                    let _ = writeln!(err, "받기: {} ({url})", human_bytes(*total));
                }
            }
            DownloadEvent::Progress { downloaded, total } => {
                let percent = downloaded * 100 / (*total).max(1);
                if self.tty {
                    if self.last.elapsed() >= Duration::from_millis(200) || downloaded == total {
                        self.last = Instant::now();
                        self.drawn = true;
                        let _ = write!(
                            err,
                            "\r{percent:>3}% {} / {}",
                            human_bytes(*downloaded),
                            human_bytes(*total)
                        );
                    }
                } else if percent >= self.last_percent + 10 {
                    self.last_percent = percent - percent % 10;
                    let _ = writeln!(err, "{percent}%");
                }
            }
            DownloadEvent::Retrying { attempt, reason } => {
                self.end_line(&mut err);
                let _ = writeln!(err, "다시 시도({attempt}): {reason}");
            }
            DownloadEvent::Verifying => {
                self.end_line(&mut err);
                let _ = writeln!(err, "sha256 확인 중");
            }
            DownloadEvent::Redownloading { reason } => {
                self.end_line(&mut err);
                let _ = writeln!(err, "검증 실패, 처음부터 다시 받음: {reason}");
            }
        }
    }

    fn end_line(&mut self, err: &mut impl Write) {
        if self.drawn {
            let _ = writeln!(err);
            self.drawn = false;
        }
    }

    fn finish(&mut self) {
        self.end_line(&mut std::io::stderr().lock());
    }
}
