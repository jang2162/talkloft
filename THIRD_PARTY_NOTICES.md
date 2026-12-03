# Third-Party Notices

talkloft는 MIT 라이선스다([LICENSE](LICENSE)). 이 파일은 저장소에 복사해 넣은 다른 프로젝트의 코드와 그 저작권 고지를 모은다. Cargo·npm 의존성의 라이선스 목록은 `scripts/gen-licenses.sh` 가 `notices/cargo-licenses.txt`·`notices/npm-licenses.txt` 로 따로 만든다([distribution.md](docs/guides/design/distribution.md) 「라이선스 고지」). 그 목록이 생기기 전에 넣은 BSD 류 Cargo 의존(opus-rs)의 절은 Android 앱이 아직 Cargo 목록을 싣지 않아 남겨 둔다.

가져온 디렉터리마다 `UPSTREAM.md`에 원본 경로, 원본 커밋, 가져온 날짜, 바꾼 점을 적고, 여기에는 프로젝트마다 아래 형식으로 한 절을 둔다.

```markdown
## <프로젝트 이름>

- 원본: <저장소 URL>
- 라이선스: <SPDX 식별자>
- 들어간 곳: <이 저장소 안 경로 목록>

<원본 LICENSE 파일의 저작권 고지 전문>
```

## Handy

- 원본: <https://github.com/cjpais/Handy>
- 원본 커밋: `48a3d8e9ee456c1c6a3b7223779271c457890b4d`
- 라이선스: MIT
- 들어간 곳:
  - `crates/audio/src/handy/` (`audio_toolkit`. 바꾼 점은 그 폴더의 `UPSTREAM.md`)
  - `crates/engine/src/supervisor/` (`engine_supervisor`, `memory.rs`. 바꾼 점은 그 폴더의 `UPSTREAM.md`)
  - `crates/engine/catalog/catalog.json` (Handy `src-tauri/src/catalog/catalog.json`에서 고른 모델 항목. 만드는 방법은 같은 폴더의 `generate.py`)
  - `crates/platform/src/paste/`, `crates/platform/src/secure_input.rs` (`paste_tx`, `secure_input.rs`, `input.rs`·`clipboard.rs` 일부. 바꾼 점은 `crates/platform/UPSTREAM.md`)

```text
MIT License

Copyright (c) 2025 CJ Pais

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Silero VAD

- 원본: <https://github.com/snakers4/silero-vad> (태그 `v4.0`, 파일 `files/silero_vad.onnx`)
- 파일: `silero_vad_v4.onnx`, 1,807,522 바이트, sha256 `a35ebf52fd3ce5f1469b2a36158dba761bc47b973ea3382b3186ca15b1f5af28`
- 라이선스: MIT
- 들어간 곳: 저장소에는 넣지 않는다. `scripts/fetch-silero-vad.sh` 가 받아 sha256 을 확인하고, 앱 빌드가 `apps/desktop/src-tauri/resources/` 에 두어 앱 번들에 넣는다. 개발 실행은 같은 스크립트의 출력 줄(`TALKLOFT_SILERO_MODEL`)을 쓴다.
- 기준 문서: [models.md](docs/guides/design/models.md) 「카탈로그」 VAD 항목. Handy 와 같은 파일이다.

```text
MIT License

Copyright (c) 2020-present Silero Team

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## opus-rs (Opus 코덱, libopus 이식)

- 원본: <https://github.com/restsend/opus-rs> (crates.io `opus-rs` `=0.1.42`). libopus 1.6 C 코드를 Rust 로 옮긴 것이라 Xiph.Org 등 libopus 저작권 고지를 함께 싣는다.
- 라이선스: BSD-3-Clause
- 들어간 곳: 저장소에 복사해 넣지 않은 Cargo 의존이다. `crates/opus`(`talkloft-opus`)가 쓰고, 바이너리 배포(데스크톱 앱·CLI·Android·릴레이 이미지)에 링크된다. BSD-3-Clause 는 바이너리 배포에 고지를 요구하므로 출시 빌드의 의존 라이선스 목록이 생기기 전까지 여기에 둔다(머리말)([D-74](docs/adr/d-74-model-relay-and-integrated-pipeline.md) 「Opus 압축 업로드」). 시험 전용 의존 `opus`(libopus 1.6.1, BSD-3-Clause)는 배포물에 들어가지 않는다.

```text
Copyright 2026 restsend.com

Copyright 2001-2023 Xiph.Org, Skype Limited, Octasic,
                    Jean-Marc Valin, Timothy B. Terriberry,
                    CSIRO, Gregory Maxwell, Mark Borgerding,
                    Erik de Castro Lopo, Mozilla, Amazon

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:

- Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.

- Redistributions in binary form must reproduce the above copyright
notice, this list of conditions and the following disclaimer in the
documentation and/or other materials provided with the distribution.

- Neither the name of Internet Society, IETF or IETF Trust, nor the
names of specific contributors, may be used to endorse or promote
products derived from this software without specific prior written
permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
``AS IS'' AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER
OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

Opus is subject to the royalty-free patent licenses which are
specified at:

Xiph.Org Foundation:
https://datatracker.ietf.org/ipr/1524/

Microsoft Corporation:
https://datatracker.ietf.org/ipr/1914/

Broadcom Corporation:
https://datatracker.ietf.org/ipr/1526/
```

## ONNX Runtime

- 원본: <https://github.com/microsoft/onnxruntime> (태그 `v1.24.2`). 배포본은 Maven Central `com.microsoft.onnxruntime:onnxruntime-android:1.24.2` AAR 의 `jni/<ABI>/libonnxruntime.so` 다. 판과 AAR sha256 은 `scripts/onnxruntime-android.env` 가 정한다.
- 라이선스: MIT. 고지 원문은 그 태그의 `LICENSE`(아래 전문)와 `ThirdPartyNotices.txt`(배포본에 정적으로 들어간 protobuf·abseil-cpp·Eigen·onnx 등의 고지, 325,054 바이트)다. **AAR 에는 고지 파일이 없다.** 같은 판의 PyPI 배포본(`onnxruntime-1.24.2-*.whl` 의 `onnxruntime/LICENSE`·`onnxruntime/ThirdPartyNotices.txt`)에도 같은 두 파일이 있다 — 2026-11-28 확인 때 GitHub 저장소 주소가 404 라 그것으로 아래 전문을 옮겼다(`LICENSE` sha256 `2f07c72751aed99790b8a4869cf2311df85a860b22ded05fa22803587a48922c`, `ThirdPartyNotices.txt` sha256 `0e07b95f3a8d6230037707c5c4a2b554d12c4cb67369669ac255635528ffcee2`).
- 들어간 곳: 저장소에는 넣지 않는다. `scripts/fetch-onnxruntime-android.sh` 가 받아 sha256 을 확인하고, `scripts/build-android-ffi.sh`·`apps/android/core-bridge` 의 Gradle 작업이 두 ABI 의 `libonnxruntime.so` 를 APK 에 싣는다(D-72 작업 C, [ffi.md](docs/guides/design/ffi.md) 「ONNX Runtime」). 데스크톱 앱·CLI 도 같은 `vad-rs` → `ort` 로 ONNX Runtime 을 들인다(`ort` 가 받는 pyke 의 미리 빌드본) — 같은 고지가 그 배포물에도 적용된다. 데스크톱 출시 번들은 아래 두 원문을 `Contents/Resources/notices/` 에 싣는다(`apps/desktop/src-tauri/tauri.bundle.conf.json`, 출시 스크립트가 `scripts/check-bundle-notices.sh` 로 확인).
- 앱 안 고지: `LICENSE` 와 `ThirdPartyNotices.txt` 원문을 `apps/android/app/src/main/assets/notices/` 에 커밋했고 Android 앱의 「판 정보·라이선스」 화면이 이 파일과 함께 보인다(D-75 작업 D). 데스크톱 앱은 같은 두 파일을 번들에 싣고 설정 창 「정보」에서 보인다. 위 sha256 은 Android 앱 시험(`CodecTest`)과 `scripts/check-bundle-notices.sh` 가 맞춘다 — 판을 올리면 셋을 함께 바꾼다.

```text
MIT License

Copyright (c) Microsoft Corporation

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
