# English pack (`en`)

This language pack is for dictation spoken in English. The current version is revision 1 with **`status: experimental`**. For the file format and the contribution steps, see the [language packs guide](../README.md).

## Dictation traits of this language

- English puts spaces between words, so nothing attaches to a word (`text.suffixes: none`). A dictionary replacement only applies when the match has a word boundary on both sides.
- English has no speech-level system like Korean polite and casual forms (`text.formality: none`). The evaluation reports the speech-level and sentence-ending metrics as "not applicable". A person checks that the cleanup did not raise the formality.
- Fillers: um, uh, er, hmm, and "like", "you know", "I mean" when used as filler. Self-corrections: "wait, actually", "scratch that", "no, I mean", "sorry, I meant".
- The pack has no mixed-language section. Support for English speakers who mix in Korean or another language is open for contribution.

## Dictionary

The dictionary has 8 vocabulary terms and 8 replacements. The terms are `talkloft` and developer terms that speech-to-text (STT) often splits or capitalizes wrongly. Every replacement is a case-insensitive regular expression that rejoins a word the STT engine wrote as two (`git hub`, `type script`, `use effect`, `next dot js`). Contributors to this repository wrote all entries. Nothing was copied from another dictionary or corpus, so the entries are MIT like the rest of the repository.

## Evaluation

The evaluation set is in [`eval/`](eval/): 22 cards, 18 in `dev` and 4 in `holdout`. Reports in [`eval/reports/`](eval/reports/) keep only `summary.md`.

- **The audio is synthetic.** [`eval/make-audio.sh`](eval/make-audio.sh) reads each `verbatim` line of the manifest with macOS `say` voices (Samantha and Daniel, 180 words per minute). Synthetic speech has cleaner fillers, self-corrections, and pronunciation than people do, so the results look better than real use. That is why the pack stays `experimental`. A set recorded by English speakers will decide `stable`.
- The evaluation settings are in [`eval/config/`](eval/config/). They are a fresh settings set with the large language model (LLM) chain left empty.

```bash
packs/en/eval/make-audio.sh ~/talkloft-eval/en
talkloft eval --manifest packs/en/eval/manifest.yaml --audio-dir ~/talkloft-eval/en \
  --config-dir packs/en/eval/config --pack packs/en
```

Keep the audio folder outside the repository.

## Known limits

- The evaluation uses synthetic voices only (see above).
- The first evaluation measured STT and dictionary replacement only, without LLM cleanup, because the machine had no LLM key or local model. Answer and summary failures, filler removal, and self-corrections in the LLM cleanup are not measured yet.
- The output check's length-ratio range (0.4 to 2.0 per style) was set for Korean. An evaluation with LLM cleanup will show whether it fits English.
- Devices installed before this version may have `stt.language: ko` saved in the `ai_coding` profile. That profile then transcribes Korean even when English is the dictation language. The app does not remove the saved value, so change the language field in that profile. New installs are not affected.
