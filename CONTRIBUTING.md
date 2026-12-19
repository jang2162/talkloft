# Contributing to Talkloft

Thank you for helping. This guide covers the development setup, the checks CI runs, the documentation rules, and how to contribute a language pack.

Talkloft is a Rust workspace with a Tauri desktop app (React UI), a command-line tool, a sync server, a model relay, and an Android app. Read the [implementation guide](docs/guides/implementation-guide.md) and the design document for the area you change ([`docs/guides/design/`](docs/guides/design/)) before you change code. The implementation guide lists the rules that must not be broken, such as never logging dictated text and never writing audio to disk.

## Development setup

You need macOS on Apple Silicon for the desktop app. The crates without OS integration also build and test on Linux.

| Tool | Version source | Install |
| --- | --- | --- |
| Rust | `rust-toolchain.toml` | `rustup toolchain install` in the repository root |
| Node.js, pnpm, CMake | `mise.toml` | `mise install node pnpm cmake` |
| JDK, cargo-ndk (Android only) | `mise.toml` | `mise install java cargo:cargo-ndk` |

Install the UI dependencies from the repository root:

```bash
mise exec -- pnpm install --frozen-lockfile
```

## Build

```bash
cargo build -p talkloft -p talkloft-app
```

This builds the command-line tool (`target/debug/talkloft`) and the desktop app. Other ways to run the app:

| Command | What it does |
| --- | --- |
| `mise exec -- pnpm --dir apps/desktop/ui tauri dev` | Runs the app with the UI dev server |
| `mise exec -- pnpm --dir apps/desktop/ui bundle` | Builds an app bundle with the UI and the Silero VAD model inside |
| `scripts/macos-dev-build.sh` | Builds a development bundle signed with a fixed certificate (`TALKLOFT_SIGNING_IDENTITY`), so macOS keeps the Accessibility permission across rebuilds |

Do not build a release bundle with `pnpm tauri build`. It succeeds without the VAD model, and the app then cannot record. The [manual check guide](docs/guides/manual-check.md) explains how to create a signing certificate and what to check in the running app.

## Checks

Run the same checks as CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) before you open a pull request.

Rust:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Do not add `--all-features`. It turns on the engine's `cuda` feature, which needs the CUDA toolkit.

Desktop UI:

```bash
mise exec -- pnpm --filter talkloft-ui typecheck
mise exec -- pnpm --filter talkloft-ui lint
mise exec -- pnpm --filter talkloft-ui test
mise exec -- pnpm --filter talkloft-ui build
```

Generated files are checked against their sources. Never edit them by hand. Regenerate them and commit the result:

| Generated file | Command |
| --- | --- |
| `apps/desktop/ui/src/bindings.ts` | `cargo run -p talkloft-app --example export_bindings` |
| `crates/ffi/bindings/kotlin/` | `scripts/gen-ffi-bindings.sh` |
| `apps/desktop/src-tauri/icons/` (except `source/`), `docs/manual/images/logo.png` | `mise exec -- node scripts/gen-icons.mjs` (macOS only, not checked by CI) |
| `packs/pack.schema.json` | `talkloft packs schema --output packs/pack.schema.json` |
| `packs/<id>/prompt-snapshot.txt` | `TALKLOFT_WRITE_PACK_SNAPSHOTS=1 cargo test -p talkloft-core --test language_packs` |

CI also runs these checks. Run the ones that match your change:

| Check | Command |
| --- | --- |
| Forbidden dependencies of `core` and `platform` | `scripts/check-forbidden-deps.sh` |
| The audio crate builds without capture (Android) | `cargo check -p talkloft-audio --no-default-features --all-targets` |
| Generated Kotlin bindings carry no dictated text as a plain `String` | `scripts/check-ffi-sensitive.sh` |
| A changed `pack.yaml` raised its `revision` by 1 | `scripts/check-pack-revisions.sh <base commit>` |

CI also builds the sync server and relay Docker images, and builds and tests the Android app.

## Documentation and decisions

- Design documents in [`docs/guides/design/`](docs/guides/design/) are the source of truth. If code has to differ from a design, propose a new decision instead of changing the code first.
- Decisions are recorded in [`docs/adr/`](docs/adr/readme.md), one file per decision (`d-NN-<topic>.md`) and one line in the decision log table. A confirmed decision is never rewritten. A new decision supplements or replaces it.
- Design and decision documents are written in Korean. Diagrams use Mermaid.
- User documentation lives in [`docs/manual/`](docs/manual/README.md). English is the source and Korean is a translation with the same file names. Update both in the same pull request, or open an issue labeled `translation`.
- Never commit recordings of a human voice, including evaluation audio. Do not commit transcripts of your own dictation either: the Korean evaluation manifest `eval/manifest.yaml` is ignored by git and tests read the synthetic fixture `eval/fixtures/synthetic-manifest.yaml` instead.
- Agent instruction files (`.ruler/`, `.guideline/`, `guideline.json`, and the generated `AGENTS.md`) are managed by the maintainers with the `guideline` tool, whose server is private. External contributors do not need to run `guideline update` or the guideline skills. `pnpm install` runs `guideline apply`, which works offline.

## Pull requests

- Keep a pull request to one topic. Describe what changed and how you checked it, including how many tests ran.
- Commit messages are in English.
- Interface text lives in `apps/desktop/ui/src/i18n/ko/` and `apps/desktop/ui/src/i18n/en/`. Add every new string in both languages.

## Language packs

A language pack teaches Talkloft how to clean up dictation in one language. The format, the limits, and the `talkloft packs` commands are described in [packs/README.md](packs/README.md). Build the command-line tool with `cargo build -p talkloft`. The binary is `target/debug/talkloft`, and the commands below call it `talkloft`. The command-line tool prints Korean text for now; only the desktop app's interface is translated. To add a new language, follow these steps.

### 1. Open an issue first

Describe how dictation works in your language:

- Does it put spaces between words?
- Does it attach particles or endings to words, like Korean or Turkish?
- Does it have a formality system, like Korean speech levels?
- Which languages do speakers often mix in?

The built-in methods are `ko_particles`, `ko_speech_levels`, and `none`. If your language needs a different method, the pack needs a code contribution as well. The issue is where we decide that.

### 2. Create the pack

Use the English pack as the starting point. It has no attached endings, no formality system, and no mixed section.

```bash
mkdir -p packs/<id>/eval/reports
cp packs/en/pack.yaml packs/<id>/pack.yaml
```

Then edit `packs/<id>/pack.yaml`:

1. Set `id`, the three `name` values, `stt.language`, and `revision: 1` with one changelog line.
2. Set `status: experimental` until a human-recorded evaluation exists.
3. Rewrite `prompt.rules` for your language. Write the rules in English and the examples in your language. The English pack's five lines show the slots: meaning and formality, fillers, self-corrections, capitalization and punctuation, technical terms.
4. Keep at least two `common` examples where the speaker asks a question or makes a request and the output only cleans it up. They teach the model not to answer dictation.
5. Add vocabulary and replacements for words the STT engine gets wrong. Add `tests.replacements` cases, including inputs that must stay unchanged.
6. Put lines that only apply when another language is mixed in under `mixed.<code>`, not in the base section.

Never write rules that ask the model to answer, translate, or summarize. The cleanup prompt only cleans dictation.

### 3. Register it in the app

Add the pack to `BUNDLED_SOURCES` in [`crates/config/src/packs.rs`](crates/config/src/packs.rs), keeping `id` order. CI fails if a directory here is not bundled.

### 4. Check it locally

```bash
talkloft packs check packs/<id> --license MIT
talkloft packs test packs/<id>
TALKLOFT_WRITE_PACK_SNAPSHOTS=1 cargo test -p talkloft-core --test language_packs
```

The last command writes `packs/<id>/prompt-snapshot.txt`: the cleanup prompt for every mixed-language choice and built-in style. Read it, then commit it with the pack. Reviewers see prompt changes in that file's diff.

### 5. Evaluate and report

Write intent cards in `packs/<id>/eval/cards.md` and expected transcripts in `packs/<id>/eval/manifest.yaml`. The manifest is committed, so it is public: write only sentences you are willing to publish, such as text read by a synthetic voice. The English set in [`en/eval/`](packs/en/eval/) is a working example. The format is shown in [`eval/manifest.example.yaml`](eval/manifest.example.yaml). The Korean set's transcripts are the maintainer's own speech and stay outside the repository ([D-83](docs/adr/d-83-private-eval-manifest.md)). Copy its `config/` folder too: it is a fresh settings set with the LLM chain left empty, so every contributor runs the same conditions. Keep audio outside the repository. Then run:

```bash
talkloft eval --manifest packs/<id>/eval/manifest.yaml --audio-dir <audio folder> \
  --config-dir packs/<id>/eval/config --pack packs/<id>
```

Commit only the run's `summary.md` to `packs/<id>/eval/reports/`. Never commit `items.jsonl` or audio, because they contain what was said. State in the report whether the audio is synthetic (for example macOS `say`) or human speech. A pack becomes `stable` after an evaluation with human recordings.

### 6. Write the pack README

`packs/<id>/README.md` covers the language's dictation traits, where dictionary entries came from, and known limits. See [`en/README.md`](packs/en/README.md).

### 7. Review

A pull request that adds a pack or changes its prompt rules needs a review from a speaker of that language. Maintainers may not read it. The reviewer checks that no rule asks for anything beyond cleanup, such as answering, translating, or summarizing.

After the pack is merged, every later change to it needs a new revision. See [Changing an existing pack](packs/README.md#changing-an-existing-pack). Pack licensing is described in [packs/README.md](packs/README.md#license).
