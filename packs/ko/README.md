# Korean pack (`ko`)

This language pack is for dictation spoken in Korean, often mixed with English developer terms. It is the default dictation language. The current version is revision 1 with `status: stable`. For the file format and the contribution steps, see the [language packs guide](../README.md).

Revision 1 moved the phase 1 built-in Korean rules into this pack without changing them. The default assembly, Korean with the `en` mixed section, produces a cleanup prompt that is byte-identical to the phase 1 prompt. Tests in `crates/core/src/cleaner/tests.rs` keep it that way.

## Dictation traits of this language

- Korean attaches particles and endings to words (`text.suffixes: ko_particles`). A dictionary replacement keeps an attached particle, the plural suffix 들, or a 하다 conjugation and replaces only the word in front. A rule with `particles: false` needs a word boundary on both sides instead.
- Korean has speech levels: formal polite (합쇼체), informal polite (해요체), and casual (해체) (`text.formality: ko_speech_levels`). The cleanup prompt tells the language model to keep the speaker's level, and the evaluation measures how often it stays the same.
- Fillers: 음, 어, 그, 저, 뭐지, and 그러니까 when used as filler. Self-corrections: 아 아니다, 아니 그게 아니라, 다시 말하면, and the English "wait, actually".
- Spacing between words (띄어쓰기) has more than one correct form, so the evaluation measures the character error rate with spaces removed.

## Mixed language: `en`

Korean developers often say English technical terms in Korean pronunciation, and speech-to-text (STT) writes them in Hangul. The `en` mixed section adds one prompt rule that restores those terms to English spelling (리액트 → React) while keeping established loanwords in Korean (서버, 데이터). It also adds three vocabulary terms and three replacements.

Turn the `en` section off for dictation that has no English terms. Then 리액트 stays as spoken.

## Dictionary

The base section has one term, `talkloft`, and one replacement (톡 로프트 → talkloft). The `en` section has React, useEffect, and Kubernetes. Contributors to this repository wrote all entries. Nothing was copied from another dictionary or corpus, so the entries are MIT like the rest of the repository.

## Evaluation

The Korean evaluation set is the repository's top-level [`eval/`](../../eval/) folder: cards in [`eval/cards.md`](../../eval/cards.md), a synthetic manifest example in [`eval/manifest.example.yaml`](../../eval/manifest.example.yaml), and reports in [`eval/reports/`](../../eval/reports/). The expected transcripts (`eval/manifest.yaml`) are the maintainer's own speech and are not in the repository ([D-83](../../docs/adr/d-83-private-eval-manifest.md)), so others cannot rerun this set. It stays there so that paths in earlier reports and decision records still work. [`eval/README.md`](eval/README.md) points to it.

Revision 1 was not evaluated separately. Because its prompt is byte-identical to phase 1, the phase 1 evaluations still apply.

## Known limits

- The `ko_particles` method only knows Korean. A language with other attached endings, such as Japanese or Turkish, needs a new method in code.
- Any change to a rule line breaks the byte-identity tests. An intended change needs a new revision, a `dev` evaluation, and updated reference values in those tests.
