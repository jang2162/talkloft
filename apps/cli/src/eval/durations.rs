//! `talkloft eval durations`: 녹음 길이를 매니페스트의 `duration_ms` 에 채운다(eval/README.md 「정답 작성」).
//!
//! 기본은 미리보기다(바뀔 발화 ID와 값). `--write` 를 줘야 매니페스트에 쓴다. 쓸 때는 `duration_ms:` 줄만 바꾸고
//! 주석과 줄 순서는 그대로 둔다. 정답 문장은 찍지 않는다 — 출력에는 발화 ID·수치·경로만 나온다.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::Args;
use talkloft_eval::{DurationPlan, Manifest, plan_durations, set_durations};

use crate::output;

#[derive(Args)]
pub struct DurationsArgs {
    /// 매니페스트 파일
    #[arg(long, default_value = "eval/manifest.yaml")]
    manifest: PathBuf,
    /// 평가 오디오(WAV) 폴더. 발화마다 `audio.builtin` 파일의 길이를 읽습니다
    #[arg(long, env = "TALKLOFT_EVAL_AUDIO")]
    audio_dir: Option<PathBuf>,
    /// 매니페스트에 저장합니다. 생략하면 변경될 값만 표시합니다
    #[arg(long)]
    write: bool,
    /// 결과를 JSON으로 표준 출력에 출력합니다
    #[arg(long)]
    json: bool,
}

pub fn run(args: DurationsArgs) -> Result<()> {
    let manifest = Manifest::load(&args.manifest)?;
    let Some(audio_dir) = &args.audio_dir else {
        bail!("평가 오디오 폴더가 없습니다. --audio-dir이나 TALKLOFT_EVAL_AUDIO로 지정하세요");
    };
    let plan = plan_durations(&manifest, audio_dir)?;
    let written = args.write && !plan.changes.is_empty();
    if written {
        let text = std::fs::read_to_string(&args.manifest)
            .with_context(|| format!("`{}`", args.manifest.display()))?;
        let edited = set_durations(&text, &plan.changes)?;
        write_replacing(&args.manifest, &edited)?;
    }
    eprintln!(
        "talkloft eval durations: 변경할 값 {}개, 변경 없음 {}개, 녹음 파일이 없어 건너뛴 발화 {}개",
        plan.changes.len(),
        plan.unchanged,
        plan.absent.len()
    );
    if args.json {
        let value = serde_json::json!({
            "manifest": args.manifest,
            "audio_dir": audio_dir,
            "written": written,
            "changes": plan.changes,
            "unchanged": plan.unchanged,
            "absent": plan.absent,
        });
        output::print(&format!("{}\n", serde_json::to_string_pretty(&value)?))?;
    } else {
        output::print(&render(&plan, &args.manifest, args.write, written))?;
    }
    Ok(())
}

fn render(plan: &DurationPlan, manifest: &Path, write: bool, written: bool) -> String {
    let mut out = String::new();
    for c in &plan.changes {
        let from = c.from.map_or("null".to_owned(), |v| v.to_string());
        out.push_str(&format!("{}: duration_ms {from} → {}\n", c.id, c.to));
    }
    if plan.changes.is_empty() {
        out.push_str("변경할 duration_ms가 없습니다.\n");
    } else if written {
        out.push_str(&format!("{}에 저장했습니다.\n", manifest.display()));
    } else if !write {
        out.push_str("미리보기입니다. 매니페스트에 쓰려면 --write를 붙이세요.\n");
    }
    out
}

/// 같은 폴더의 임시 파일에 쓰고 바꿔 넣는다. 쓰다 멈춰도 매니페스트가 반쯤 쓰인 채 남지 않는다.
fn write_replacing(path: &Path, text: &str) -> Result<()> {
    let tmp = path.with_extension("yaml.durations-tmp");
    std::fs::write(&tmp, text).with_context(|| format!("`{}`", tmp.display()))?;
    if let Err(error) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(error).with_context(|| format!("`{}`", path.display()));
    }
    Ok(())
}
