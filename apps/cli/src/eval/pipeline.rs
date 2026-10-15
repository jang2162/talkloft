//! `talkloft eval [--realtime]`: 오디오부터 돌리는 평가를 runtime 으로 조립한다.
//!
//! 설정·키·모델·VAD 는 앱과 같은 [`Runtime::start`] 로 얻는다. 평가 쪽에서 제공자를 따로 만들면 앱과 다른
//! 구성으로 재게 된다(evaluation.md 「채점 도구」).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use talkloft_audio::{ChunkSegmenter, SpeechChunk, VadResources};
use talkloft_config::config_file::{SttDevice, VadBackend, VadConfig};
use talkloft_config::{FileKind, Profile, Sources};
use talkloft_core::{AudioChunk, Cleaner, Replacer, SttProvider};
use talkloft_eval::{
    EvalError, LlmStage, Manifest, Mic, MicFilter, PipelineEnv, PipelineInput, PipelineOptions,
    PipelineRun, ProfilePlan, Segmenter, SplitFilter, SttCache, SttModelKey, VadKey, read_wav,
};
use talkloft_runtime::{Assembly, Paths, Runtime, RuntimeOptions};
use talkloft_store::PromptVersionSource;

/// 실행 결과 폴더에 같이 남기는 설정 사본(evaluation.md 「채점 도구」 출력).
pub const CONFIG_SNAPSHOT_FILE: &str = "config.snapshot.yaml";

/// 명령줄 덮어쓰기.
#[derive(Debug, Clone, Default)]
pub struct Overrides {
    pub stt: Option<String>,
    pub llm: Option<String>,
    pub vad_pause_ms: Option<u32>,
}

/// 오디오 폴더에서 고른 split·마이크의 녹음을 읽는다. 매니페스트에 적혔지만 폴더에 없는 녹음은 돌리지 않고
/// 채점 단계에서 「출력 없음」으로 남는다(USB 녹음은 없는 날도 있다). 형식이 틀린 파일은 돌리기 전에 멈춘다.
pub fn read_inputs(
    manifest: &Manifest,
    audio_dir: &Path,
    split: SplitFilter,
    mic: MicFilter,
) -> Result<(Vec<PipelineInput>, usize)> {
    if !audio_dir.is_dir() {
        bail!(
            "오디오 폴더 `{}`가 없다(--audio-dir 또는 TALKLOFT_EVAL_AUDIO)",
            audio_dir.display()
        );
    }
    let mut inputs = Vec::new();
    let mut absent = 0;
    for item in manifest.select(split) {
        for m in [Mic::Builtin, Mic::Usb] {
            let Some(file) = item.audio_file(m).filter(|_| mic.includes(m)) else {
                continue;
            };
            let path = audio_dir.join(file);
            if !path.is_file() {
                absent += 1;
                continue;
            }
            inputs.push(PipelineInput {
                key: talkloft_eval::ItemKey::new(item.id.clone(), m),
                profile: item.profile.clone(),
                audio: read_wav(&path)?,
            });
        }
    }
    Ok((inputs, absent))
}

/// 앱과 같은 방법으로 runtime 을 띄운다. `config_dir` 이 있으면 설정만 그 폴더에서 읽고, 모델·기록이 있는
/// 데이터 폴더는 이 OS 의 기본 위치를 쓴다(`talkloft models download` 가 받은 모델을 그대로 쓴다).
/// 실행이 쓴 설정 폴더의 원문. 시작할 때 읽어 둔다 — 실행 중(실시간 모드는 수 분)에 다음 실험을 위해
/// 고친 설정이 이 실행의 스냅숏에 들어가면 `compare` 에서 무엇이 달랐는지 잘못 읽게 된다.
pub struct CapturedConfig {
    pub dir: PathBuf,
    sources: Sources,
}

impl CapturedConfig {
    pub fn read(dir: &Path) -> Result<Self> {
        let sources =
            Sources::read_dir(dir).with_context(|| format!("설정 폴더 `{}`", dir.display()))?;
        Ok(Self {
            dir: dir.to_path_buf(),
            sources,
        })
    }
}

/// `Runtime` 과, 그 runtime 이 읽은 설정 폴더의 원문. 원문은 `Runtime::start` 바로 뒤에 읽는다 — 앞에서
/// 읽으면 첫 실행에 만든 기본 파일이 빠진다.
pub fn start_runtime(config_dir: Option<&Path>) -> Result<(Runtime, CapturedConfig)> {
    let mut options = RuntimeOptions::system()?;
    if let Some(dir) = config_dir {
        options.paths = Paths::new(dir, options.paths.data_dir);
    }
    let (runtime, report) = Runtime::start(options)?;
    let captured = CapturedConfig::read(&runtime.paths().config_dir)?;
    for file in &report.created_files {
        eprintln!(
            "talkloft eval: 기본 설정 파일을 만들었다: {}",
            file.display()
        );
    }
    for warning in &report.warnings {
        eprintln!("talkloft eval: 설정 경고: {warning}");
    }
    for problem in &report.key_problems {
        // 제공자 이름과 사유만 싣는다. 키 값은 이 구조에 없다.
        eprintln!(
            "talkloft eval: LLM 제공자 `{}` 의 키를 얻지 못했다({}). 이 제공자는 실패하고 체인의 다음 칸으로 간다",
            problem.provider, problem.error
        );
    }
    Ok((runtime, captured))
}

/// [`PipelineEnv`] 를 runtime 으로 채운다.
pub struct CliEnv {
    runtime: Arc<Runtime>,
    assembly: Arc<Assembly>,
    overrides: Overrides,
    vad: VadConfig,
    vad_resources: VadResources,
}

impl CliEnv {
    pub fn new(runtime: Arc<Runtime>, overrides: Overrides) -> Self {
        let assembly = runtime.assembly();
        let mut vad = assembly.config().config.vad.clone();
        if let Some(pause_ms) = overrides.vad_pause_ms {
            vad.pause_ms = pause_ms;
        }
        let vad_resources = runtime.vad_resources().clone();
        Self {
            runtime,
            assembly,
            overrides,
            vad,
            vad_resources,
        }
    }

    fn profile(&self, id: &str) -> Result<&Profile, EvalError> {
        let profiles = &self.assembly.config().profiles;
        profiles.get(id).ok_or_else(|| {
            let known: Vec<&str> = profiles.profiles.iter().map(|p| p.id.as_str()).collect();
            EvalError::Pipeline(format!(
                "매니페스트의 프로필 `{id}`가 profiles.yaml 에 없다(있는 것: {})",
                known.join(", ")
            ))
        })
    }

    /// 실행 결과 머리에 남길 프로필별 STT 제공자와 LLM 체인.
    pub fn describe(
        &self,
        profiles: &[String],
    ) -> (BTreeMap<String, String>, BTreeMap<String, Vec<String>>) {
        let mut stt = BTreeMap::new();
        let mut llm = BTreeMap::new();
        for id in profiles {
            let Ok(profile) = self.profile(id) else {
                continue;
            };
            stt.insert(id.clone(), self.stt_name(profile));
            llm.insert(id.clone(), self.llm_names(profile));
        }
        (stt, llm)
    }

    fn stt_name(&self, profile: &Profile) -> String {
        self.overrides
            .stt
            .clone()
            .unwrap_or_else(|| self.assembly.stt_provider_name(Some(profile)).to_owned())
    }

    fn llm_names(&self, profile: &Profile) -> Vec<String> {
        match &self.overrides.llm {
            Some(name) => vec![name.clone()],
            None => profile
                .llm
                .chain
                .clone()
                .unwrap_or_else(|| self.assembly.config().config.llm.chain.clone()),
        }
    }

    /// 조각 나누기를 정하는 값 전부. 필드를 하나씩 꺼낸다 — `vad` 설정이나 VAD 자원에 필드가 늘면 여기서
    /// 컴파일이 깨져, 캐시 키에 넣을지 정하게 한다(넣지 않으면 다른 설정의 전사를 캐시에서 꺼낸다).
    pub fn vad_key_of(vad: &VadConfig, resources: &VadResources) -> VadKey {
        let VadConfig {
            backend,
            pause_ms,
            max_chunk_ms,
        } = vad;
        let VadResources { silero_model } = resources;
        let (backend, silero_model) = match backend {
            VadBackend::Silero => ("silero", silero_model.as_deref().and_then(file_fingerprint)),
            VadBackend::Earshot => ("earshot", None),
        };
        VadKey {
            backend: backend.to_owned(),
            pause_ms: *pause_ms,
            max_chunk_ms: *max_chunk_ms,
            silero_model,
        }
    }
}

fn pipeline_error(error: impl std::fmt::Display) -> EvalError {
    EvalError::Pipeline(error.to_string())
}

impl PipelineEnv for CliEnv {
    fn plan(&self, profile_id: &str) -> Result<ProfilePlan, EvalError> {
        let profile = self.profile(profile_id)?;
        let stt_provider = self.stt_name(profile);
        if !self
            .assembly
            .config()
            .config
            .stt
            .providers
            .contains_key(&stt_provider)
        {
            return Err(EvalError::Pipeline(format!(
                "STT 제공자 `{stt_provider}`가 config.yaml 의 `stt.providers` 에 없다"
            )));
        }
        let chain = self
            .assembly
            .llm_chain(&self.llm_names(profile))
            .map_err(pipeline_error)?;
        let llm = (!chain.entries().is_empty()).then(|| LlmStage {
            chain,
            // `source` 는 프롬프트 버전을 기록할 때만 쓰인다. 평가는 기록하지 않는다.
            cleaner: Cleaner::new(
                profile,
                &self.assembly.config().prompts,
                &self.assembly.config().dictionary,
                PromptVersionSource::AppUpdate,
            ),
        });
        Ok(ProfilePlan {
            stt_provider,
            stt_settings: self.assembly.stt_settings(Some(profile)),
            llm,
        })
    }

    fn stt_model_key(&self, provider: &str) -> Result<SttModelKey, EvalError> {
        let config = self
            .assembly
            .config()
            .config
            .stt
            .providers
            .get(provider)
            .ok_or_else(|| {
                EvalError::Pipeline(format!("`stt.providers` 에 `{provider}`가 없다"))
            })?;
        let spec = talkloft_runtime::stt::model_spec(self.runtime.models(), provider, config)
            .map_err(pipeline_error)?;
        Ok(match &spec.catalog {
            Some((model, file)) => SttModelKey {
                model: model.id.clone(),
                quant: Some(file.quant.clone()),
                fingerprint: Some(format!(
                    "sha256:{}",
                    spec.verified_sha256.as_deref().unwrap_or(&file.sha256)
                )),
                engine: Some(engine_version()),
            },
            None => SttModelKey {
                model: spec.path.display().to_string(),
                quant: None,
                fingerprint: file_fingerprint(&spec.path),
                engine: Some(engine_version()),
            },
        })
    }

    fn stt_devices(&self, provider: &str) -> Vec<String> {
        let device = self
            .assembly
            .config()
            .config
            .stt
            .providers
            .get(provider)
            .map(|p| p.device);
        devices_for(device.unwrap_or(SttDevice::Auto))
    }

    fn load_stt(&self, provider: &str) -> Result<Arc<dyn SttProvider>, EvalError> {
        eprintln!("talkloft eval: STT 제공자 `{provider}` 를 올린다");
        let stt = self.runtime.load_stt(provider).map_err(pipeline_error)?;
        Ok(Arc::new(stt))
    }

    fn segmenter(&self) -> Result<Box<dyn Segmenter>, EvalError> {
        let segmenter =
            ChunkSegmenter::from_config(&self.vad, &self.vad_resources).map_err(pipeline_error)?;
        Ok(Box::new(VadSegmenter(segmenter)))
    }

    fn vad_key(&self) -> VadKey {
        Self::vad_key_of(&self.vad, &self.vad_resources)
    }

    fn replacer(&self) -> Arc<Replacer> {
        Arc::clone(self.assembly.replacer())
    }
}

/// 엔진 워커가 쓰는 transcribe.cpp 의 판: 바인딩 크레이트 판과 네이티브 라이브러리 커밋. 워커는 이 실행 파일
/// 자신이므로(workspace.md 「실행 파일」) 이 프로세스에 링크된 판이 곧 워커의 판이다.
fn engine_version() -> String {
    format!(
        "transcribe-cpp {} ({})",
        transcribe_cpp::compiled_version(),
        transcribe_cpp::version_commit()
    )
}

/// 설정의 `device` 로 전사를 처리할 수 있는 실제 장치, 바라는 순서. `auto` 는 GPU 를 먼저 쓰고 안 되면
/// CPU 로 다시 시도하므로(engine 의 GPU 실패 시 CPU 재시도) 둘 다 허락한다. `gpu` 는 실패하면 CPU 로
/// 떨어질 수 있지만, GPU 결과를 바란 실행에 CPU 결과를 캐시에서 꺼내 주지는 않는다.
fn devices_for(device: SttDevice) -> Vec<String> {
    match device {
        SttDevice::Cpu => vec!["cpu".to_owned()],
        SttDevice::Gpu => vec!["gpu".to_owned()],
        SttDevice::Auto => vec!["gpu".to_owned(), "cpu".to_owned()],
    }
}

/// 카탈로그 밖 STT 모델(`model_path`)과 Silero VAD 모델은 검증된 sha256 이 없다. 큰 파일을 매번 해시하지 않고
/// 크기와 수정 시각으로 같은 파일인지 본다.
fn file_fingerprint(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some(format!("size:{},mtime:{}", meta.len(), mtime.as_secs()))
}

/// 앱의 녹음과 같은 `ChunkSegmenter`. 조각 모양만 core 의 것으로 옮긴다(audio 의 `RecordingSource` 와 같은 변환).
struct VadSegmenter(ChunkSegmenter);

fn to_core_chunk(chunk: SpeechChunk) -> AudioChunk {
    let end_ms = chunk.start_ms + chunk.duration_ms();
    AudioChunk {
        pcm: chunk.pcm,
        start_ms: chunk.start_ms,
        end_ms,
    }
}

impl Segmenter for VadSegmenter {
    fn push(&mut self, pcm: &[f32], emit: &mut dyn FnMut(AudioChunk)) {
        self.0.push(pcm, &mut |c| emit(to_core_chunk(c)));
    }

    fn finish(&mut self, emit: &mut dyn FnMut(AudioChunk)) {
        self.0.finish(&mut |c| emit(to_core_chunk(c)));
    }
}

/// 파이프라인을 돌린다. 진행 안내는 표준 오류에 ID·수치만 쓴다.
pub fn run(
    env: Arc<CliEnv>,
    inputs: Vec<PipelineInput>,
    options: PipelineOptions,
) -> Result<PipelineRun> {
    let tokio = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("비동기 런타임을 만들지 못했다")?;
    let run = tokio.block_on(talkloft_eval::run_pipeline(env, inputs, options, |p| {
        let mut line = format!(
            "talkloft eval: [{}/{}] {} {}",
            p.index + 1,
            p.total,
            p.key,
            p.stt_status
        );
        if p.cached {
            line.push_str(", STT 캐시");
        }
        if let Some(ms) = p.tail_latency_ms {
            let _ = write!(line, ", 꼬리 지연 {ms} ms");
        }
        eprintln!("{line}");
    }))?;
    Ok(run)
}

pub fn cache_for(dir: &Path, enabled: bool) -> Option<SttCache> {
    enabled.then(|| SttCache::new(dir))
}

/// 실행에 쓴 설정 파일 원문과 명령줄 덮어쓰기. 파일은 사람이 쓴 원본 그대로 싣는다 — 다시 직렬화하면
/// 주석과 순서가 사라져 무엇을 바꿨는지 보기 어렵다. API 키는 설정 파일에 참조(`keychain:`·`env:`)로만
/// 있지만(규칙 5) `base_url` 의 userinfo·쿼리에 키를 넣는 서버가 있어 `config.yaml` 의 URL 은 그 둘을 가린다.
pub fn config_snapshot(captured: &CapturedConfig, overrides: &Overrides, vad: &VadKey) -> String {
    let (config_dir, sources) = (&captured.dir, &captured.sources);
    let mut out = String::from(
        "# talkloft eval 이 이 실행에 쓴 설정. files 는 설정 폴더의 원문이고, overrides 는 명령줄 덮어쓰기다.\n",
    );
    let _ = writeln!(
        out,
        "config_dir: {}",
        yaml_string(&config_dir.display().to_string())
    );
    out.push_str("overrides:\n");
    let opt = |v: &Option<String>| v.as_deref().map_or("null".to_owned(), yaml_string);
    let _ = writeln!(out, "  stt: {}", opt(&overrides.stt));
    let _ = writeln!(out, "  llm: {}", opt(&overrides.llm));
    let _ = writeln!(
        out,
        "  vad_pause_ms: {}",
        overrides
            .vad_pause_ms
            .map_or("null".to_owned(), |v| v.to_string())
    );
    let _ = writeln!(
        out,
        "vad: {{ backend: {}, pause_ms: {}, max_chunk_ms: {}, silero_model: {} }}",
        vad.backend,
        vad.pause_ms,
        vad.max_chunk_ms,
        opt(&vad.silero_model)
    );
    out.push_str("files:\n");
    let config = sources.config.as_deref().map(redact_url_secrets);
    let files = [
        (FileKind::Config.file_name().to_owned(), &config),
        (FileKind::Profiles.file_name().to_owned(), &sources.profiles),
        (
            FileKind::Dictionary.file_name().to_owned(),
            &sources.dictionary,
        ),
        ("prompts/rules.md".to_owned(), &sources.rules),
        (FileKind::Styles.file_name().to_owned(), &sources.styles),
        (FileKind::Examples.file_name().to_owned(), &sources.examples),
    ];
    for (name, text) in files {
        match text {
            Some(text) => {
                // 들여쓰기를 명시해(`|4`) 첫 줄이 공백으로 시작해도 같은 원문으로 읽힌다. 끝 줄바꿈은 `+` 로 그대로 둔다.
                let _ = writeln!(out, "  {name}: |4+");
                for line in text.lines() {
                    if line.is_empty() {
                        out.push('\n');
                    } else {
                        let _ = writeln!(out, "      {line}");
                    }
                }
            }
            None => {
                let _ = writeln!(out, "  {name}: null   # 없음(기본값으로 읽음)");
            }
        }
    }
    out
}

fn yaml_string(s: &str) -> String {
    serde_json::to_string(s).expect("string serializes")
}

const REDACTED: &str = "<redacted>";

/// 원문의 URL(`scheme://…`, 주석 안 포함)마다 userinfo(`user:pass@`)와 쿼리(`?…`, 뒤의 `#…` 까지)를 가린다.
/// URL 은 공백이나 따옴표에서 끝난다고 본다. 나머지 글자는 그대로 둔다. 가리는 범위는 새는 쪽보다 넓게 잡는다:
/// 쿼리 앞의 마지막 `@` 까지를 모두 userinfo 로 본다 — 비밀번호에 `/` 를 이스케이프하지 않고 쓴 URL 도
/// 가리려는 것이고, 경로에 `@` 가 있으면 호스트까지 가려진다.
fn redact_url_secrets(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (head, tail) = rest.split_at(at + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\''))
            .unwrap_or(tail.len());
        let (url, after) = tail.split_at(end);
        let (before_query, query) = url.split_at(url.find('?').unwrap_or(url.len()));
        match before_query.rfind('@') {
            Some(i) => {
                out.push_str(REDACTED);
                out.push_str(&before_query[i..]);
            }
            None => out.push_str(before_query),
        }
        if !query.is_empty() {
            out.push('?');
            out.push_str(REDACTED);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_keeps_each_file_verbatim() {
        let dir = tempfile::tempdir().unwrap();
        let config = "version: 1\n\n  indented: first\n# 주석\nvad:\n  pause_ms: 300\n";
        std::fs::write(dir.path().join("config.yaml"), config).unwrap();
        std::fs::create_dir(dir.path().join("prompts")).unwrap();
        std::fs::write(dir.path().join("prompts/rules.md"), "- 존댓말 유지\n").unwrap();
        let overrides = Overrides {
            stt: Some("local".into()),
            llm: None,
            vad_pause_ms: Some(300),
        };
        let vad = VadKey {
            backend: "earshot".into(),
            pause_ms: 300,
            max_chunk_ms: 12_000,
            silero_model: None,
        };

        let captured = CapturedConfig::read(dir.path()).unwrap();
        // 읽어 둔 뒤 고친 설정은 스냅숏에 들어가지 않는다.
        std::fs::write(
            dir.path().join("config.yaml"),
            "version: 1\n# 실행 중에 고침\n",
        )
        .unwrap();
        let text = config_snapshot(&captured, &overrides, &vad);
        assert!(!text.contains("실행 중에 고침"), "{text}");

        let docs = yaml_rust2::YamlLoader::load_from_str(&text).unwrap();
        let doc = &docs[0];
        assert_eq!(doc["files"]["config.yaml"].as_str(), Some(config));
        assert_eq!(
            doc["files"]["prompts/rules.md"].as_str(),
            Some("- 존댓말 유지\n")
        );
        assert!(doc["files"]["profiles.yaml"].is_null());
        assert_eq!(doc["overrides"]["stt"].as_str(), Some("local"));
        assert!(doc["overrides"]["llm"].is_null());
        assert_eq!(doc["overrides"]["vad_pause_ms"].as_i64(), Some(300));
        assert_eq!(doc["vad"]["backend"].as_str(), Some("earshot"));
    }

    #[test]
    fn snapshot_hides_url_userinfo_and_query_in_config() {
        let dir = tempfile::tempdir().unwrap();
        let config = "\
llm:
  providers:
    local:
      base_url: http://localhost:11434/v1   # 그대로 남는다
    proxy:
      base_url: \"https://user:s3cret@proxy.example.com/v1?api-key=k3y&x=1#frag\"
    # 예전 주소: https://old:p/w@old.example.com/v1?token=t0ken
";
        std::fs::write(dir.path().join("config.yaml"), config).unwrap();
        // 프롬프트는 사람이 쓴 내용이라 가리지 않는다.
        std::fs::create_dir(dir.path().join("prompts")).unwrap();
        std::fs::write(
            dir.path().join("prompts/rules.md"),
            "- 링크 https://example.com/a?b=c 는 그대로\n",
        )
        .unwrap();
        let vad = VadKey {
            backend: "silero".into(),
            pause_ms: 400,
            max_chunk_ms: 12_000,
            silero_model: Some("size:1,mtime:2".into()),
        };

        let captured = CapturedConfig::read(dir.path()).unwrap();
        let text = config_snapshot(&captured, &Overrides::default(), &vad);

        for secret in ["user", "s3cret", "k3y", "frag", "old:p", "p/w", "t0ken"] {
            assert!(!text.contains(secret), "{secret}: {text}");
        }
        let docs = yaml_rust2::YamlLoader::load_from_str(&text).unwrap();
        let config = docs[0]["files"]["config.yaml"].as_str().unwrap();
        assert!(
            config.contains("base_url: http://localhost:11434/v1   # 그대로 남는다"),
            "{config}"
        );
        assert!(
            config.contains("base_url: \"https://<redacted>@proxy.example.com/v1?<redacted>\""),
            "{config}"
        );
        assert!(
            config.contains("https://<redacted>@old.example.com/v1?<redacted>\n"),
            "{config}"
        );
        assert_eq!(
            docs[0]["files"]["prompts/rules.md"].as_str(),
            Some("- 링크 https://example.com/a?b=c 는 그대로\n")
        );
        assert_eq!(
            docs[0]["vad"]["silero_model"].as_str(),
            Some("size:1,mtime:2")
        );
    }

    #[test]
    fn vad_key_takes_every_field_and_the_silero_file() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("silero_vad_v4.onnx");
        std::fs::write(&model, b"onnx").unwrap();
        let resources = VadResources {
            silero_model: Some(model.clone()),
        };
        let silero = VadConfig {
            backend: VadBackend::Silero,
            pause_ms: 350,
            max_chunk_ms: 9_000,
        };

        let key = CliEnv::vad_key_of(&silero, &resources);
        assert_eq!(
            (key.backend.as_str(), key.pause_ms, key.max_chunk_ms),
            ("silero", 350, 9_000)
        );
        assert_eq!(key.silero_model, file_fingerprint(&model));
        assert!(key.silero_model.as_deref().unwrap().starts_with("size:4,"));

        // 같은 이름의 다른 모델 파일이면 다른 키다.
        std::fs::write(&model, b"other onnx").unwrap();
        assert_ne!(CliEnv::vad_key_of(&silero, &resources), key);

        // Earshot 은 모델 파일을 쓰지 않는다.
        let earshot = VadConfig {
            backend: VadBackend::Earshot,
            ..silero
        };
        assert_eq!(CliEnv::vad_key_of(&earshot, &resources).silero_model, None);
    }
}
