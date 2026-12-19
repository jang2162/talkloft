#!/usr/bin/env bash
# macOS 출시 빌드: Talkloft.app(앱 + CLI)을 만들어 서명·공증하고 .dmg 로 묶는다(distribution.md
# 「공개 배포: macOS」·「출시 빌드 과정」). 개발 빌드는 scripts/macos-dev-build.sh 를 쓴다.
#
# 서명 값이 없으면 서명 단계만 건너뛰고(임시 서명 `-`) 파일 이름에 `unsigned` 를 붙인다.
#
#   TALKLOFT_RELEASE_SIGNING_IDENTITY  키체인의 「Developer ID Application: …」 인증서 이름 또는 SHA-1.
#                                      개발용 TALKLOFT_SIGNING_IDENTITY 와 일부러 이름이 다르다. 셸에 개발용
#                                      자체 서명 인증서를 넣어 둔 채 돌려도 출시 빌드가 그것으로 서명되지 않게.
#   공증(서명할 때만). 둘 중 하나를 준다.
#     TALKLOFT_NOTARY_KEY_PATH         App Store Connect API 키 파일(AuthKey_XXXX.p8) 경로
#     TALKLOFT_NOTARY_KEY_ID           그 키의 Key ID
#     TALKLOFT_NOTARY_ISSUER           Issuer ID(UUID)
#   또는
#     TALKLOFT_NOTARY_PROFILE          `xcrun notarytool store-credentials` 로 키체인에 넣은 프로필 이름
#   TALKLOFT_RELEASE_KEYCHAIN          주면 인증서를 이 키체인 파일에서만 찾는다(검색 목록에 없는 임시 키체인으로 시험할 때).
#   TALKLOFT_SKIP_NOTARIZATION=1       서명만 하고 공증하지 않는다(로컬에서 서명 흐름만 볼 때). 이름에 `unnotarized`.
#   TALKLOFT_RELEASE_STEP              all(기본) | build | package | updater. 출시 워크플로는 나눠 부른다: build 는 서명 값을
#                                      읽지 않고 번들만 만들고(CLI 까지 넣는다), package 는 그 번들을 서명·공증해 dmg 로 묶고,
#                                      updater 는 서명을 마친 번들로 자동 업데이트 산출물을 만든다. 비밀값과 잠금이 풀린 키체인이
#                                      빌드(의존성 build.rs·tauri build) 동안 없고, 업데이터 비밀키는 그 단계에만 있게 하려는 나눔이다.
#   자동 업데이트(updater 단계, all 은 package 뒤에 이어 돈다. scripts/macos-updater-artifacts.sh):
#     TAURI_SIGNING_PRIVATE_KEY        업데이터 비밀키. 없으면 이 단계를 건너뛴다(latest.json 을 만들지 않는다).
#     TAURI_SIGNING_PRIVATE_KEY_PASSWORD  그 키의 암호. 둘 중 하나만 있으면 실패한다.
#     TALKLOFT_UPDATE_BASE_URL         .app.tar.gz 를 내려받을 주소의 앞부분. 기본은 이 판 태그의 GitHub Release
#                                      (https://github.com/jang2162/talkloft/releases/download/v<판>).
#     임시 서명(unsigned) 번들은 자동 업데이트로 내보내지 않는다(건너뛴다) — 받은 기존 사용자의 접근성·마이크 권한이
#     풀린다. 인증서로 서명했는데 공증 표가 붙지 않은 번들은 실패한다(TALKLOFT_SKIP_NOTARIZATION=1 로 로컬에서 볼 때만 받는다).
#   TALKLOFT_EXPECT_VERSION            주면 앱 버전(Cargo 작업 공간 버전)과 같은지 본다. 앞의 `v` 는 뗀다. 출시 워크플로가 태그로 넣는다.
#
# 결과: target/release/dist/Talkloft_<버전>_aarch64[_unsigned|_unnotarized].dmg 와 같은 이름의 .sha256
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" || "$(uname -m)" != "arm64" ]]; then
  echo "error: Apple Silicon macOS 전용 스크립트다(D-01)." >&2
  exit 1
fi

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

step="${TALKLOFT_RELEASE_STEP:-all}"
case "$step" in
  all | build | package | updater) ;;
  *)
    echo "error: TALKLOFT_RELEASE_STEP='$step' 는 all·build·package·updater 중 하나여야 한다." >&2
    exit 1
    ;;
esac

# 업데이터 비밀값은 둘 다 있거나 둘 다 없어야 한다. 일부만 넣은 실수는 긴 빌드 전에 멈춘다.
if [[ "$step" == "all" || "$step" == "updater" ]]; then
  if [[ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" && -z "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}" ]] ||
    [[ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" && -n "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}" ]]; then
    echo "error: TAURI_SIGNING_PRIVATE_KEY·TAURI_SIGNING_PRIVATE_KEY_PASSWORD 는 둘 다 있거나 둘 다 없어야 한다." >&2
    exit 1
  fi
fi

if [[ ( "$step" == "all" || "$step" == "build" ) && ! -x apps/desktop/ui/node_modules/.bin/tauri ]]; then
  echo "error: apps/desktop/ui/node_modules/.bin/tauri 가 없다. 먼저 저장소 루트에서 pnpm install 을 돌린다." >&2
  exit 1
fi

entitlements="$repo_root/apps/desktop/src-tauri/Entitlements.plist"
release_conf="$repo_root/apps/desktop/src-tauri/tauri.release.conf.json"

# 최소 macOS 버전의 원본은 출시 설정 하나다. 같은 값으로 모든 코드를 컴파일한다: rustc·cc·cmake 가
# MACOSX_DEPLOYMENT_TARGET 을 읽는다. 주지 않으면 transcribe.cpp(cmake)는 빌드한 컴퓨터의 macOS 를
# 대상으로 컴파일되는데, 링커는 실행 파일에 rustc 기본값(11.0)을 적어 더 낮은 macOS 에서 열린 뒤 깨질 수 있다.
min_macos="$(plutil -extract bundle.macOS.minimumSystemVersion raw -o - "$release_conf")"
export MACOSX_DEPLOYMENT_TARGET="$min_macos"

# --- 서명·공증 값 고르기 -------------------------------------------------------
# build 단계는 서명 값을 읽지 않는다. all 은 빌드 전에 골라 값이 틀렸으면 긴 빌드를 기다리지 않고 멈춘다.
mode=build
sign_with=""
if [[ "$step" == "all" || "$step" == "package" ]]; then
  identity="${TALKLOFT_RELEASE_SIGNING_IDENTITY:-}"
  notary_args=()
  if [[ -n "${TALKLOFT_NOTARY_PROFILE:-}" ]]; then
    notary_args=(--keychain-profile "$TALKLOFT_NOTARY_PROFILE")
  elif [[ -n "${TALKLOFT_NOTARY_KEY_PATH:-}${TALKLOFT_NOTARY_KEY_ID:-}${TALKLOFT_NOTARY_ISSUER:-}" ]]; then
    if [[ -z "${TALKLOFT_NOTARY_KEY_PATH:-}" || -z "${TALKLOFT_NOTARY_KEY_ID:-}" || -z "${TALKLOFT_NOTARY_ISSUER:-}" ]]; then
      echo "error: TALKLOFT_NOTARY_KEY_PATH·TALKLOFT_NOTARY_KEY_ID·TALKLOFT_NOTARY_ISSUER 는 셋 다 있어야 한다." >&2
      exit 1
    fi
    if [[ ! -f "$TALKLOFT_NOTARY_KEY_PATH" ]]; then
      echo "error: TALKLOFT_NOTARY_KEY_PATH='$TALKLOFT_NOTARY_KEY_PATH' 파일이 없다." >&2
      exit 1
    fi
    notary_args=(--key "$TALKLOFT_NOTARY_KEY_PATH" --key-id "$TALKLOFT_NOTARY_KEY_ID" --issuer "$TALKLOFT_NOTARY_ISSUER")
  fi

  if [[ -z "$identity" || "$identity" == "-" ]] && [[ ${#notary_args[@]} -gt 0 ]]; then
    # 비밀값 일부만 넣은 실수가 조용히 unsigned 빌드가 되지 않게 한다.
    echo "error: 공증 값(TALKLOFT_NOTARY_*)은 있는데 서명 인증서(TALKLOFT_RELEASE_SIGNING_IDENTITY)가 없다." >&2
    exit 1
  fi

  if [[ -z "$identity" ]]; then
    mode=unsigned
    sign_with="-"
    echo "warning: TALKLOFT_RELEASE_SIGNING_IDENTITY 가 없어 서명·공증을 건너뛴다(임시 서명, 이름에 unsigned)." >&2
  elif [[ "$identity" == "-" ]]; then
    # 서명 흐름을 인증서 없이 볼 때. 공증은 임시 서명을 받지 않는다.
    mode=unsigned
    sign_with="-"
  else
    keychain_args=()
    if [[ -n "${TALKLOFT_RELEASE_KEYCHAIN:-}" ]]; then
      keychain_args=("$TALKLOFT_RELEASE_KEYCHAIN")
    fi
    identities="$(security find-identity -p codesigning ${keychain_args[@]+"${keychain_args[@]}"})"
    if ! grep -qF -- "$identity" <<<"$identities"; then
      echo "error: TALKLOFT_RELEASE_SIGNING_IDENTITY='$identity' 인 코드 서명 인증서가 키체인에 없다." >&2
      echo "       security find-identity -p codesigning 로 확인한다." >&2
      exit 1
    fi
    sign_with="$identity"
    if [[ ${#notary_args[@]} -gt 0 ]]; then
      mode=notarized
    elif [[ "${TALKLOFT_SKIP_NOTARIZATION:-}" == "1" ]]; then
      mode=unnotarized
    else
      echo "error: 서명 인증서는 있는데 공증 값이 없다. TALKLOFT_NOTARY_* 를 주거나, 공증 없이 보려면 TALKLOFT_SKIP_NOTARIZATION=1." >&2
      exit 1
    fi
  fi
fi

# --- 버전 -------------------------------------------------------------------
pkgid="$(cargo pkgid -p talkloft-app)"
version="${pkgid##*@}"
expect="${TALKLOFT_EXPECT_VERSION:-}"
expect="${expect#v}"
if [[ -n "$expect" && "$expect" != "$version" ]]; then
  echo "error: 앱 버전 $version 이 기대한 $expect 과 다르다(태그와 Cargo.toml 의 workspace.package.version)." >&2
  exit 1
fi

echo "release: version=$version step=$step mode=$mode min_macos=$min_macos"

app="target/release/bundle/macos/Talkloft.app"
dist="target/release/dist"

# --- 자동 업데이트 산출물 -------------------------------------------------------
# 서명을 마친 번들(공증 표까지 붙은 것)을 묶어 업데이터 키로 서명하고 latest.json 을 만든다. updater 단계는 이것만 하고,
# all 은 dmg 뒤에 부른다.
make_updater_artifacts() {
  if [[ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" ]]; then
    echo "updater: TAURI_SIGNING_PRIVATE_KEY 가 없어 자동 업데이트 산출물(.app.tar.gz·.sig·latest.json)을 만들지 않는다." >&2
    return 0
  fi
  if [[ ! -x "$app/Contents/MacOS/talkloft-app" ]]; then
    echo "error: $app 이 없다. 먼저 build·package 단계로 서명한 번들을 만든다." >&2
    exit 1
  fi
  # `-dvv` 여야 한다: `-dv` 는 Authority 줄을 내지 않아 Developer ID 서명도 알아보지 못한다(scripts/codesign-kind.sh).
  local info kind
  info="$(codesign -dvv "$app" 2>&1 || true)"
  kind="$(scripts/codesign-kind.sh <<<"$info")"
  if [[ "$kind" != "developer_id" ]]; then
    echo "warning: $app 이 Developer ID 로 서명되지 않아($kind) 자동 업데이트 산출물을 만들지 않는다." >&2
    return 0
  fi
  if ! xcrun stapler validate "$app" >/dev/null 2>&1 && [[ "${TALKLOFT_SKIP_NOTARIZATION:-}" != "1" ]]; then
    echo "error: $app 에 공증 표가 붙지 않았다. 공증하지 않은 번들은 자동 업데이트로 내보내지 않는다." >&2
    exit 1
  fi
  scripts/macos-updater-artifacts.sh "$app" "$version" "$dist" \
    "${TALKLOFT_UPDATE_BASE_URL:-https://github.com/jang2162/talkloft/releases/download/v$version}"
}

if [[ "$step" == "updater" ]]; then
  make_updater_artifacts
  exit 0
fi

# --- 빌드 -------------------------------------------------------------------
if [[ "$step" != "package" ]]; then
  cargo build --release --locked -p talkloft
  # Tauri 번들러가 스스로 서명·공증하지 않게 한다. 서명은 CLI 를 넣은 뒤 아래에서 한 번에 한다.
  env -u APPLE_SIGNING_IDENTITY -u APPLE_CERTIFICATE -u APPLE_CERTIFICATE_PASSWORD \
    -u APPLE_ID -u APPLE_PASSWORD -u APPLE_TEAM_ID \
    -u APPLE_API_KEY -u APPLE_API_ISSUER -u APPLE_API_KEY_PATH \
    pnpm --dir apps/desktop/ui bundle --bundles app --config "$release_conf"

  plist="$app/Contents/Info.plist"
  # 사용 문구가 없으면 macOS 는 마이크 요청 창을 띄우지 않고 조용히 막는다(소스: apps/desktop/src-tauri/Info.plist).
  if ! /usr/libexec/PlistBuddy -c 'Print :NSMicrophoneUsageDescription' "$plist" >/dev/null 2>&1; then
    echo "error: $plist 에 NSMicrophoneUsageDescription 이 없다." >&2
    exit 1
  fi
  if [[ "$(/usr/libexec/PlistBuddy -c 'Print :LSMinimumSystemVersion' "$plist" 2>/dev/null)" != "$min_macos" ]]; then
    echo "error: $plist 의 LSMinimumSystemVersion 이 $min_macos 가 아니다(출시 설정이 합쳐지지 않았다)." >&2
    exit 1
  fi
  # 판·번들 식별자·실행 파일 이름이 원본과 같은지.
  scripts/check-bundle-plist.sh "$app" "$version"
  if [[ ! -f "$app/Contents/Resources/silero_vad_v4.onnx" ]]; then
    echo "error: 번들에 silero_vad_v4.onnx 가 없다(models.md 「카탈로그」)." >&2
    exit 1
  fi
  # 라이선스 고지(THIRD_PARTY_NOTICES.md, ONNX Runtime 원문, Cargo·npm 의존 목록)가 원본과 같게 실렸는지(distribution.md 「라이선스 고지」).
  scripts/check-bundle-notices.sh "$app"
  # CLI 는 번들 안에 둔다. 설정 창의 「CLI 설치」가 이 경로에 링크를 건다(D-21).
  cp target/release/talkloft "$app/Contents/MacOS/talkloft"
fi

if [[ "$step" == "build" ]]; then
  echo "built bundle: $app (서명은 TALKLOFT_RELEASE_STEP=package 로 한다)"
  exit 0
fi
if [[ ! -x "$app/Contents/MacOS/talkloft-app" || ! -x "$app/Contents/MacOS/talkloft" ]]; then
  echo "error: $app 에 앱·CLI 실행 파일이 없다. 먼저 TALKLOFT_RELEASE_STEP=build 로 번들을 만든다." >&2
  exit 1
fi
# 서명하면 번들을 더 고칠 수 없다. 서명 전에 고지가 실린 번들인지 한 번 더 본다(package 만 따로 돌 때).
scripts/check-bundle-notices.sh "$app"

# --- 서명 -------------------------------------------------------------------
# 안쪽 실행 파일부터 서명하고 번들을 마지막에 서명한다(--deep 으로 서명하지 않는다).
# hardened runtime 에서는 audio-input entitlement 가 없으면 녹음이 무음이 된다. CLI 도 마이크를 열 수 있어 같이 준다.
# 식별자는 개발 빌드와 같다(번들 dev.talkloft.desktop 은 Info.plist 에서, CLI 는 dev.talkloft.cli. D-32).
sign_args=(--force --options runtime --entitlements "$entitlements" --sign "$sign_with")
if [[ -n "${TALKLOFT_RELEASE_KEYCHAIN:-}" && "$sign_with" != "-" ]]; then
  sign_args+=(--keychain "$TALKLOFT_RELEASE_KEYCHAIN")
fi
if [[ "$sign_with" == "-" ]]; then
  sign_args+=(--timestamp=none)
else
  # 공증은 보안 타임스탬프를 요구한다.
  sign_args+=(--timestamp)
fi
codesign "${sign_args[@]}" --identifier dev.talkloft.cli "$app/Contents/MacOS/talkloft"
codesign "${sign_args[@]}" "$app"

codesign --verify --deep --strict --verbose=2 "$app"
# 출력을 변수에 받은 뒤 본다. `codesign … | grep -q` 는 grep 이 먼저 끝나 codesign 이 SIGPIPE 를 받으면
# pipefail 때문에 맞았는데도 실패로 읽힌다.
for exe in "$app/Contents/MacOS/talkloft-app" "$app/Contents/MacOS/talkloft"; do
  info="$(codesign -dv "$exe" 2>&1)"
  ents="$(codesign -d --entitlements - --xml "$exe" 2>/dev/null)"
  # 임시 서명이면 flags=0x10002(adhoc,runtime), 인증서 서명이면 flags=0x10000(runtime) 이다.
  if ! grep -qE 'flags=0x[0-9a-f]+\([^)]*runtime' <<<"$info"; then
    echo "error: $exe 에 hardened runtime 이 켜지지 않았다." >&2
    exit 1
  fi
  if ! grep -q 'com.apple.security.device.audio-input' <<<"$ents"; then
    echo "error: $exe 에 audio-input entitlement 가 없다." >&2
    exit 1
  fi
done

# --- 공증 -------------------------------------------------------------------
work="target/release/dist-work"
rm -rf "$work"
mkdir -p "$work"

notarize() {
  local file="$1" result status id
  # 실패해도 여기서 멈추지 않는다. 아래에서 상태를 보고 공증 기록(log)을 출력한 뒤 실패한다.
  result="$(xcrun notarytool submit "$file" "${notary_args[@]}" --wait --timeout 2h --output-format json)" || true
  status="$(plutil -extract status raw -o - - <<<"$result" 2>/dev/null || true)"
  id="$(plutil -extract id raw -o - - <<<"$result" 2>/dev/null || true)"
  echo "notarytool: $file id=$id status=$status"
  if [[ "$status" != "Accepted" ]]; then
    if [[ -n "$id" ]]; then
      xcrun notarytool log "$id" "${notary_args[@]}" >&2 || true
    fi
    echo "error: 공증이 통과하지 않았다($file, status=$status)." >&2
    exit 1
  fi
}

if [[ "$mode" == "notarized" ]]; then
  # 앱에도 공증 결과를 붙여 둔다. dmg 에서 꺼낸 앱을 네트워크 없이 처음 열어도 Gatekeeper 가 통과시킨다.
  ditto -c -k --keepParent "$app" "$work/Talkloft.zip"
  notarize "$work/Talkloft.zip"
  xcrun stapler staple "$app"
  xcrun stapler validate "$app"
fi

# --- dmg --------------------------------------------------------------------
# Tauri 의 dmg 번들은 Finder 를 AppleScript 로 움직여 창 배치를 꾸민다. CI·무음 확인에서 화면을 건드리지 않게
# hdiutil 로 앱과 /Applications 링크만 넣어 만든다.
case "$mode" in
  notarized) suffix="" ;;
  unnotarized) suffix="_unnotarized" ;;
  *) suffix="_unsigned" ;;
esac
mkdir -p "$dist"
dmg="$dist/Talkloft_${version}_aarch64${suffix}.dmg"
rm -f "$dmg" "$dmg.sha256"

stage="$work/stage"
mkdir -p "$stage"
ditto "$app" "$stage/Talkloft.app"
ln -s /Applications "$stage/Applications"
hdiutil create -volname Talkloft -srcfolder "$stage" -fs HFS+ -format UDZO -ov "$dmg"

if [[ "$sign_with" != "-" ]]; then
  dmg_sign_args=(--force --timestamp --sign "$sign_with")
  if [[ -n "${TALKLOFT_RELEASE_KEYCHAIN:-}" ]]; then
    dmg_sign_args+=(--keychain "$TALKLOFT_RELEASE_KEYCHAIN")
  fi
  codesign "${dmg_sign_args[@]}" "$dmg"
  codesign --verify --strict --verbose=2 "$dmg"
fi
if [[ "$mode" == "notarized" ]]; then
  notarize "$dmg"
  xcrun stapler staple "$dmg"
  xcrun stapler validate "$dmg"
  # 받아들인 것만으로는 모자란다: 로컬 규칙으로도 accepted 가 나온다. 공증한 Developer ID 로 받아들였는지 본다.
  for assessed in \
    "$(spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg" 2>&1)" \
    "$(spctl --assess --type execute --verbose=2 "$app" 2>&1)"; do
    echo "$assessed"
    if ! grep -qxF "source=Notarized Developer ID" <<<"$assessed"; then
      echo "error: Gatekeeper 가 공증한 Developer ID 로 보지 않는다." >&2
      exit 1
    fi
  done
fi

(cd "$dist" && shasum -a 256 "$(basename "$dmg")" >"$(basename "$dmg").sha256")
rm -rf "$work"

echo "built: $dmg (mode: $mode, signed with: $sign_with)"

if [[ "$step" == "all" ]]; then
  make_updater_artifacts
fi
