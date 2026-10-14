//! Keeps the prompt and vocabulary out of re-logged worker output.
//!
//! talkloft addition, not from Handy. transcribe.cpp warnings can quote the
//! prompt or vocabulary (e.g. that a prompt was truncated), and the parent
//! re-logs every worker stderr line and quotes the last ones in crash
//! reports. logging.md (D-24): a worker log line holding a `prompt` or
//! `vocabulary` value keeps only its length.
//!
//! Two rules, either one redacts a line: it mentions a prompt or vocabulary
//! at all, or it contains one of the values of the run in flight. The first
//! catches values the parent no longer remembers; the second, lines that
//! quote a value without naming it. Transcript text the worker might print
//! is not covered: the parent cannot know it before the reply.

use std::borrow::Cow;
use std::sync::Mutex;

use super::worker::LOG_LINE_PREFIX;

/// The sensitive values of the latest run. Shared between the owner thread
/// (which sets them before each run) and the stderr readers.
#[derive(Default)]
pub(super) struct Redactor {
    values: Mutex<Vec<String>>,
}

impl Redactor {
    /// Remember the values of the run about to start. Kept until the next
    /// run: the worker's output about a run can arrive after its reply.
    pub(super) fn set(&self, values: impl IntoIterator<Item = String>) {
        let values = values.into_iter().filter(|v| !v.trim().is_empty());
        *self.values.lock().unwrap_or_else(|e| e.into_inner()) = values.collect();
    }

    pub(super) fn redact<'a>(&self, line: &'a str) -> Cow<'a, str> {
        let values = self.values.lock().unwrap_or_else(|e| e.into_inner());
        redact_worker_line(line, &values)
    }
}

/// Redact one worker stderr line. A structured log line
/// (`\x01LEVEL\ttarget\tmessage`) keeps its prefix so the parent can still
/// read its level; only the message is replaced.
pub(super) fn redact_worker_line<'a>(line: &'a str, values: &[String]) -> Cow<'a, str> {
    if let Some(rest) = line.strip_prefix(LOG_LINE_PREFIX) {
        let mut parts = rest.splitn(3, '\t');
        if let (Some(level), Some(target), Some(message)) =
            (parts.next(), parts.next(), parts.next())
        {
            return match redact_text(message, values) {
                Cow::Borrowed(_) => Cow::Borrowed(line),
                Cow::Owned(message) => {
                    Cow::Owned(format!("{LOG_LINE_PREFIX}{level}\t{target}\t{message}"))
                }
            };
        }
    }
    redact_text(line, values)
}

/// An engine error message on its way into a log or trace (as a
/// `ProviderError` detail): the same rules as a worker line.
pub(crate) fn redact_error_detail(message: &str, values: &[String]) -> String {
    redact_text(message, values).into_owned()
}

fn redact_text<'a>(text: &'a str, values: &[String]) -> Cow<'a, str> {
    let lower = text.to_lowercase();
    let mentions = lower.contains("prompt") || lower.contains("vocab");
    if mentions || values.iter().any(|value| text.contains(value.as_str())) {
        Cow::Owned(format!("<redacted len={}>", text.chars().count()))
    } else {
        Cow::Borrowed(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> Vec<String> {
        vec!["쿠버네티스".to_string(), "앞 조각 텍스트".to_string()]
    }

    #[test]
    fn plain_lines_pass_through() {
        let line = "ggml_metal_init: found device: Apple M4";
        assert!(matches!(
            redact_worker_line(line, &values()),
            Cow::Borrowed(l) if l == line
        ));
    }

    #[test]
    fn a_line_naming_the_prompt_keeps_only_its_length() {
        let line = "whisper: initial Prompt truncated to 224 tokens: 앞 조각";
        assert_eq!(
            redact_worker_line(line, &[]),
            format!("<redacted len={}>", line.chars().count())
        );
        assert!(redact_worker_line("vocabulary: kubectl, helm", &[]).starts_with("<redacted"));
    }

    #[test]
    fn a_line_quoting_a_value_is_redacted_even_without_naming_it() {
        let out = redact_worker_line("decoder warning near 쿠버네티스 token", &values());
        assert!(out.starts_with("<redacted len="), "{out}");
        assert!(!out.contains("쿠버네티스"));
    }

    #[test]
    fn structured_lines_keep_their_level_and_target() {
        let line = format!("{LOG_LINE_PREFIX}WARN\ttranscribe_cpp\tprompt: 앞 조각 텍스트");
        let out = redact_worker_line(&line, &values());
        assert_eq!(
            out,
            format!("{LOG_LINE_PREFIX}WARN\ttranscribe_cpp\t<redacted len=16>")
        );
    }

    #[test]
    fn redactor_ignores_blank_values_and_replaces_old_ones() {
        let redactor = Redactor::default();
        redactor.set(["".to_string(), "  ".to_string(), "helm".to_string()]);
        assert!(redactor
            .redact("installing helm chart")
            .starts_with("<redacted"));
        assert_eq!(redactor.redact("nothing here"), "nothing here");
        redactor.set(["kubectl".to_string()]);
        assert_eq!(
            redactor.redact("installing helm chart"),
            "installing helm chart"
        );
    }
}
