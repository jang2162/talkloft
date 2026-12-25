//! 최근 오디오 보관(playground.md 「최근 오디오 보관 (선택)」, D-10·D-17). 오디오를 디스크에 쓰는 곳은 이 파일
//! 하나다(구현 안내 규칙 4의 예외). `history.keep_recent_audio.enabled` 가 거짓이면 [`RecentAudio::keep`] 은 폴더도
//! 만들지 않는다.
//!
//! - 자리: `<데이터 폴더>/audio/recent/<발화 ULID>.wav`. 기록의 `audio_path` 는 데이터 폴더 기준 상대 경로다.
//!   디버그용 `keep_audio`(`audio/`)와 하위 폴더를 나눠, 정리·`purge-audio` 가 그쪽을 건드리지 않는다.
//! - 형식: VAD 를 거치지 않은 녹음 전체(16 kHz 모노)를 32비트 float WAV 로. 엔진에 넣는 값 그대로라 다시 돌릴 때
//!   같은 소리다. 다시 돌릴 때 지금 VAD 설정으로 다시 자른다(`retry_last` 와 같다).
//! - 암호화하지 않는다(D-10: 로컬 DB 처럼 OS 디스크 암호화에 맡긴다). unix 에서 폴더 0700, 파일 0600.
//! - 정리([`RecentAudio::prune`]): 꺼져 있으면 모두, 켜져 있으면 기록을 지운 발화, `hours` 가 지난 것, 새것부터
//!   `count` 개 밖의 것을 지운다. 시각은 파일 이름의 ULID(녹음을 시작한 때)다.
//! - 로그에는 발화 ID·경로·개수만 남는다(규칙 3).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use talkloft_config::config_file::KeepRecentAudio;
use talkloft_store::{GoneUtterances, UnixMillis, UtteranceId};

/// 데이터 폴더 안의 보관 폴더. `audio_path` 의 앞부분이기도 하다(`/` 로 잇는다 — OS 와 상관없이 같은 값).
pub const RECENT_AUDIO_DIR: &str = "audio/recent";

/// 녹음의 표본율. audio `STT_SAMPLE_RATE` 와 같다(runtime 은 그 값을 따른다).
const SAMPLE_RATE: u32 = talkloft_audio::STT_SAMPLE_RATE;

/// 행이 없는 파일을 지우기 전에 기다리는 시간. 받아쓰기는 파일을 쓴 뒤 행을 기록한다 — 그 사이에 다른 발화의
/// 정리가 끼어들어도 방금 쓴 파일을 지우지 않게 한다.
pub const ORPHAN_GRACE: Duration = Duration::from_secs(5 * 60);

/// 데이터 폴더 하나의 보관 오디오.
#[derive(Clone, Debug)]
pub struct RecentAudio {
    data_dir: PathBuf,
}

impl RecentAudio {
    pub fn in_data_dir(data_dir: &Path) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
        }
    }

    /// 보관 폴더.
    pub fn dir(&self) -> PathBuf {
        self.data_dir.join(RECENT_AUDIO_DIR)
    }

    /// 켜져 있으면 녹음 `pcm` 을 `id` 의 파일로 쓰고 `audio_path`(상대 경로)를 돌려준다. 꺼져 있으면 아무것도 쓰지 않고
    /// `None` 이다. 같은 이름이 있으면 덮지 않고 실패한다. 실패하면 쓰다 만 파일을 지운다.
    pub fn keep(
        &self,
        settings: &KeepRecentAudio,
        id: UtteranceId,
        pcm: &[f32],
    ) -> io::Result<Option<String>> {
        if !settings.enabled {
            return Ok(None);
        }
        let dir = self.dir();
        create_private_dir(&dir)?;
        let name = file_name(id);
        let path = dir.join(&name);
        // 같은 이름이 있으면 여기서 실패한다 — 남의 파일은 지우지 않는다.
        let file = create_private_file(&path)?;
        if let Err(error) = write_wav(file, pcm) {
            let _ = fs::remove_file(&path);
            return Err(error);
        }
        let relative = format!("{RECENT_AUDIO_DIR}/{name}");
        tracing::info!(utterance = %id, audio_path = %relative, "recent audio kept");
        Ok(Some(relative))
    }

    /// 보관 규칙대로 지운다. `gone` 은 받은 발화 ID 중 기록을 지웠거나(톰스톤) 행이 없는 것을 돌려준다(store
    /// `gone_utterances`). 지운 기록의 파일은 바로, 행이 없는 파일은 [`ORPHAN_GRACE`] 보다 오래됐을 때만 지운다. 지운
    /// 수를 돌려준다. 읽지 못한 폴더·지우지 못한 파일은 로그에 남기고 건너뛴다.
    pub fn prune(
        &self,
        settings: &KeepRecentAudio,
        now: UnixMillis,
        gone: impl FnOnce(&[UtteranceId]) -> GoneUtterances,
    ) -> usize {
        let mut kept = self.list();
        if kept.is_empty() {
            return 0;
        }
        let mut remove: Vec<PathBuf> = Vec::new();
        if settings.enabled {
            let ids: Vec<UtteranceId> = kept.iter().map(|(id, _)| *id).collect();
            let gone = gone(&ids);
            let oldest_allowed = now.0 - i64::from(settings.hours) * 3_600_000;
            // 새것부터.
            kept.sort_by_key(|(id, _)| std::cmp::Reverse(*id));
            let mut survivors = 0u32;
            for (id, path) in kept {
                let recorded = i64::try_from(id.as_ulid().timestamp_ms()).unwrap_or(i64::MAX);
                let expired = recorded < oldest_allowed;
                let deleted = gone.deleted.contains(&id)
                    || (gone.missing.contains(&id) && older_than(&path, ORPHAN_GRACE));
                if expired || deleted || survivors >= settings.count {
                    remove.push(path);
                } else {
                    survivors += 1;
                }
            }
        } else {
            remove.extend(kept.into_iter().map(|(_, path)| path));
        }
        let removed = remove_all(&remove);
        if removed > 0 {
            tracing::info!(removed, enabled = settings.enabled, "recent audio pruned");
        }
        removed
    }

    /// 보관 오디오를 모두 지운다(`talkloft traces purge-audio`). 보관 폴더의 `<ULID>.wav` 만 지운다. 폴더가 없으면 0.
    pub fn purge(&self) -> io::Result<usize> {
        let dir = self.dir();
        if !dir.exists() {
            return Ok(0);
        }
        // 폴더를 읽지 못하면 실패로 알린다 — 지웠다고 보이면 안 된다.
        fs::read_dir(&dir)?;
        let paths: Vec<PathBuf> = self.list().into_iter().map(|(_, path)| path).collect();
        let removed = remove_all(&paths);
        if removed < paths.len() {
            return Err(io::Error::other(format!(
                "{}개 중 {}개를 삭제하지 못했습니다",
                paths.len(),
                paths.len() - removed
            )));
        }
        tracing::info!(removed, "recent audio purged");
        Ok(removed)
    }

    /// 기록의 `audio_path` 로 보관 오디오를 읽는다. 이 모듈이 만든 꼴(`audio/recent/<ULID>.wav`)이 아니거나 파일이
    /// 없으면 `None` 이다 — 기록 DB 의 값으로 데이터 폴더 밖을 읽지 않는다.
    pub fn read(&self, audio_path: &str) -> Result<Option<Vec<f32>>, String> {
        let Some(path) = self.locate(audio_path) else {
            return Ok(None);
        };
        read_wav(&path)
            .map(Some)
            .map_err(|e| format!("`{audio_path}`: {e}"))
    }

    /// 기록의 `audio_path` 가 가리키는 보관 파일이 지금 있는가. 기록에는 경로가 남고 파일은 보관 정책(개수·시간)이나
    /// 사람이 지웠을 수 있다 — 플레이그라운드가 「보관한 오디오로 음성 인식부터」를 고를 때 본다(D-69).
    pub fn exists(&self, audio_path: &str) -> bool {
        self.locate(audio_path).is_some()
    }

    /// 이 모듈이 쓴 꼴(`audio/recent/<ULID>.wav`)의 경로이고 파일이 있으면 그 파일.
    fn locate(&self, audio_path: &str) -> Option<PathBuf> {
        let name = audio_path
            .strip_prefix(RECENT_AUDIO_DIR)
            .and_then(|rest| rest.strip_prefix('/'))?;
        parse_name(name)?;
        let path = self.dir().join(name);
        path.is_file().then_some(path)
    }

    /// 보관 폴더의 (발화 ID, 경로). 이름이 `<ULID>.wav` 가 아닌 파일은 이 모듈 것이 아니라 건드리지 않는다.
    fn list(&self) -> Vec<(UtteranceId, PathBuf)> {
        let Ok(entries) = fs::read_dir(self.dir()) else {
            return Vec::new();
        };
        entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| {
                let name = e.file_name();
                parse_name(name.to_str()?).map(|id| (id, e.path()))
            })
            .collect()
    }
}

fn file_name(id: UtteranceId) -> String {
    format!("{id}.wav")
}

fn parse_name(name: &str) -> Option<UtteranceId> {
    name.strip_suffix(".wav")?.parse().ok()
}

/// 파일을 쓴 지 `age` 넘게 지났는가. 쓴 시각을 읽지 못하면 지났다고 본다(지워도 되는 쪽). 쓴 시각이 지금보다 뒤면
/// (시계를 뒤로 돌림) 방금 쓴 것으로 본다 — 행을 아직 기록하지 않은 파일을 지우지 않게.
fn older_than(path: &Path, age: Duration) -> bool {
    let Ok(modified) = fs::metadata(path).and_then(|m| m.modified()) else {
        return true;
    };
    SystemTime::now()
        .duration_since(modified)
        .is_ok_and(|elapsed| elapsed >= age)
}

/// 지운 수. 이미 없는 파일(다른 정리가 먼저 지움 — 앱의 1분 정리와 `purge-audio` 가 겹칠 때)도 지운 것으로 센다.
fn remove_all(paths: &[PathBuf]) -> usize {
    paths
        .iter()
        .filter(|path| match fs::remove_file(path) {
            Ok(()) => true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => true,
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "recent audio not removed");
                false
            }
        })
        .count()
}

fn create_private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)
}

fn create_private_file(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn write_wav(file: fs::File, pcm: &[f32]) -> io::Result<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer =
        hound::WavWriter::new(io::BufWriter::new(file), spec).map_err(io::Error::other)?;
    for &sample in pcm {
        writer.write_sample(sample).map_err(io::Error::other)?;
    }
    writer.finalize().map_err(io::Error::other)
}

fn read_wav(path: &Path) -> Result<Vec<f32>, String> {
    let reader = hound::WavReader::open(path).map_err(|e| e.to_string())?;
    let spec = reader.spec();
    if spec.channels != 1
        || spec.sample_rate != SAMPLE_RATE
        || spec.sample_format != hound::SampleFormat::Float
        || spec.bits_per_sample != 32
    {
        return Err(format!(
            "16 kHz 모노 32비트 float WAV가 아닙니다({} Hz, {}채널)",
            spec.sample_rate, spec.channels
        ));
    }
    reader
        .into_samples::<f32>()
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use ulid::Ulid;

    use super::*;

    fn on(count: u32, hours: u32) -> KeepRecentAudio {
        KeepRecentAudio {
            enabled: true,
            count,
            hours,
        }
    }

    fn off() -> KeepRecentAudio {
        KeepRecentAudio::default()
    }

    /// `ms` 시각(UTC 밀리초)에 시작한 발화 ID.
    fn id_at(ms: u64) -> UtteranceId {
        UtteranceId::from_ulid(Ulid::from_parts(ms, rand_bits(ms)))
    }

    fn rand_bits(ms: u64) -> u128 {
        u128::from(ms) * 7 + 1
    }

    const NOW: u64 = 1_800_000_000_000;
    const HOUR: u64 = 3_600_000;

    fn nothing_gone(_: &[UtteranceId]) -> GoneUtterances {
        GoneUtterances::default()
    }

    fn stored(audio: &RecentAudio) -> Vec<UtteranceId> {
        let mut ids: Vec<UtteranceId> = audio.list().into_iter().map(|(id, _)| id).collect();
        ids.sort();
        ids
    }

    #[test]
    fn disabled_keeps_nothing_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let audio = RecentAudio::in_data_dir(dir.path());

        let kept = audio
            .keep(&off(), UtteranceId::new(), &[0.1; 1600])
            .unwrap();

        assert_eq!(kept, None);
        assert!(!dir.path().join("audio").exists(), "폴더도 만들지 않는다");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    /// 보관 파일이 실제로 있을 때만 있다고 본다(D-69 플레이그라운드: 기록에 경로만 남고 파일이 지워진 발화).
    #[test]
    fn exists_only_when_the_kept_file_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let audio = RecentAudio::in_data_dir(dir.path());
        let id = UtteranceId::new();
        let path = audio.keep(&on(20, 24), id, &[0.1; 160]).unwrap().unwrap();
        assert!(audio.exists(&path));
        fs::remove_file(dir.path().join(&path)).unwrap();
        assert!(!audio.exists(&path), "기록에 경로만 남음");
        assert!(!audio.exists("elsewhere/a.wav"), "다른 꼴의 경로");
        assert!(!audio.exists("audio/recent/not-an-id.wav"));
    }

    #[test]
    fn kept_audio_round_trips_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let audio = RecentAudio::in_data_dir(dir.path());
        let id = UtteranceId::new();
        let pcm: Vec<f32> = (0..16_000)
            .map(|i| (i as f32 * 0.013).sin() * 0.7)
            .collect();

        let path = audio.keep(&on(20, 24), id, &pcm).unwrap().unwrap();

        assert_eq!(path, format!("audio/recent/{id}.wav"));
        assert_eq!(audio.read(&path).unwrap().unwrap(), pcm);
        // 같은 이름은 덮지 않는다.
        assert!(audio.keep(&on(20, 24), id, &pcm).is_err());
        assert_eq!(audio.read(&path).unwrap().unwrap(), pcm);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&dir.path().join(&path)), 0o600);
            assert_eq!(mode(&audio.dir()), 0o700);
        }
    }

    #[test]
    fn prune_drops_oldest_beyond_count() {
        let dir = tempfile::tempdir().unwrap();
        let audio = RecentAudio::in_data_dir(dir.path());
        let ids: Vec<UtteranceId> = (1..=5).map(|i| id_at(NOW - i * 60_000)).collect();
        for id in &ids {
            audio.keep(&on(20, 24), *id, &[0.0; 160]).unwrap();
        }

        let removed = audio.prune(&on(3, 24), UnixMillis(NOW as i64), nothing_gone);

        assert_eq!(removed, 2);
        let mut newest: Vec<UtteranceId> = ids[..3].to_vec();
        newest.sort();
        assert_eq!(stored(&audio), newest);
    }

    #[test]
    fn prune_drops_older_than_hours() {
        let dir = tempfile::tempdir().unwrap();
        let audio = RecentAudio::in_data_dir(dir.path());
        let fresh = id_at(NOW - 2 * HOUR + 1);
        let stale = id_at(NOW - 2 * HOUR - 1);
        for id in [fresh, stale] {
            audio.keep(&on(20, 24), id, &[0.0; 160]).unwrap();
        }

        assert_eq!(
            audio.prune(&on(20, 2), UnixMillis(NOW as i64), nothing_gone),
            1
        );
        assert_eq!(stored(&audio), [fresh]);
    }

    #[test]
    fn prune_drops_deleted_records_and_old_orphans_but_spares_files_just_written() {
        let dir = tempfile::tempdir().unwrap();
        let audio = RecentAudio::in_data_dir(dir.path());
        let deleted = id_at(NOW - 60_000);
        let old_orphan = id_at(NOW - 50_000);
        let fresh_orphan = id_at(NOW - 30_000);
        let live = id_at(NOW - 10_000);
        for id in [deleted, old_orphan, fresh_orphan, live] {
            audio.keep(&on(20, 24), id, &[0.0; 160]).unwrap();
        }
        // 행이 없는 파일 하나는 쓴 지 오래됐다(보존 기간 정리로 행을 실제로 지움).
        let old = SystemTime::now() - ORPHAN_GRACE - Duration::from_secs(1);
        fs::File::options()
            .write(true)
            .open(audio.dir().join(file_name(old_orphan)))
            .unwrap()
            .set_modified(old)
            .unwrap();
        let gone = |ids: &[UtteranceId]| {
            assert_eq!(ids.len(), 4);
            GoneUtterances {
                deleted: [deleted].into_iter().collect(),
                missing: [old_orphan, fresh_orphan].into_iter().collect(),
            }
        };

        assert_eq!(audio.prune(&on(20, 24), UnixMillis(NOW as i64), gone), 2);
        let mut left = vec![fresh_orphan, live];
        left.sort();
        assert_eq!(
            stored(&audio),
            left,
            "방금 쓴 파일은 행이 아직 없어도 남는다"
        );
    }

    #[test]
    fn a_fresh_orphan_written_in_the_future_is_spared() {
        let dir = tempfile::tempdir().unwrap();
        let audio = RecentAudio::in_data_dir(dir.path());
        let orphan = id_at(NOW - 10_000);
        audio.keep(&on(20, 24), orphan, &[0.0; 160]).unwrap();
        // 시계를 뒤로 돌린 뒤처럼 쓴 시각이 지금보다 뒤다.
        fs::File::options()
            .write(true)
            .open(audio.dir().join(file_name(orphan)))
            .unwrap()
            .set_modified(SystemTime::now() + Duration::from_secs(3_600))
            .unwrap();
        let gone = |_: &[UtteranceId]| GoneUtterances {
            missing: [orphan].into_iter().collect(),
            ..GoneUtterances::default()
        };

        assert_eq!(audio.prune(&on(20, 24), UnixMillis(NOW as i64), gone), 0);
        assert_eq!(stored(&audio), [orphan]);
    }

    #[test]
    fn files_already_removed_count_as_removed() {
        let dir = tempfile::tempdir().unwrap();
        let audio = RecentAudio::in_data_dir(dir.path());
        audio.keep(&on(20, 24), id_at(NOW), &[0.0; 160]).unwrap();
        let listed: Vec<PathBuf> = audio.list().into_iter().map(|(_, p)| p).collect();
        // 목록을 읽은 뒤 다른 정리(앱의 1분 정리)가 먼저 지웠다.
        fs::remove_file(&listed[0]).unwrap();

        assert_eq!(remove_all(&listed), 1);
    }

    #[test]
    fn disabled_prune_removes_everything() {
        let dir = tempfile::tempdir().unwrap();
        let audio = RecentAudio::in_data_dir(dir.path());
        for i in 0..3 {
            audio
                .keep(&on(20, 24), id_at(NOW - i), &[0.0; 160])
                .unwrap();
        }

        assert_eq!(audio.prune(&off(), UnixMillis(NOW as i64), nothing_gone), 3);
        assert!(stored(&audio).is_empty());
    }

    #[test]
    fn purge_removes_only_recent_wavs() {
        let dir = tempfile::tempdir().unwrap();
        let audio = RecentAudio::in_data_dir(dir.path());
        for i in 0..2 {
            audio
                .keep(&on(20, 24), id_at(NOW - i), &[0.0; 160])
                .unwrap();
        }
        let foreign = audio.dir().join("notes.txt");
        fs::write(&foreign, "사람이 둔 파일").unwrap();
        let debug = dir.path().join("audio/debug.wav");
        fs::write(&debug, b"keep_audio").unwrap();

        assert_eq!(audio.purge().unwrap(), 2);
        assert!(stored(&audio).is_empty());
        assert!(foreign.exists());
        assert!(debug.exists());
        // 없는 폴더는 0.
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(RecentAudio::in_data_dir(empty.path()).purge().unwrap(), 0);
    }

    #[test]
    fn read_refuses_other_paths() {
        let dir = tempfile::tempdir().unwrap();
        let audio = RecentAudio::in_data_dir(dir.path());
        let id = UtteranceId::new();
        audio.keep(&on(20, 24), id, &[0.5; 160]).unwrap();
        fs::write(dir.path().join("secret.wav"), b"x").unwrap();

        for path in [
            "../secret.wav".to_owned(),
            "audio/recent/../../secret.wav".to_owned(),
            format!("/{RECENT_AUDIO_DIR}/{id}.wav"),
            format!("audio/{id}.wav"),
            "audio/recent/notes.wav".to_owned(),
        ] {
            assert_eq!(audio.read(&path).unwrap(), None, "{path}");
        }
        // 지운 파일도 없음이다.
        audio.purge().unwrap();
        assert_eq!(audio.read(&format!("audio/recent/{id}.wav")).unwrap(), None);
    }
}
