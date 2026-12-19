#!/usr/bin/env bash
# 자동 업데이트 산출물(distribution.md 「자동 업데이트」·「출시 빌드 과정」): 서명을 마친 Talkloft.app 을 .app.tar.gz 로
# 묶고, 업데이터 비밀키로 서명(.sig)하고, 앱이 확인하는 latest.json 을 만든다.
#
#   scripts/macos-updater-artifacts.sh <Talkloft.app> <판> <내보낼 폴더> <내려받기 주소의 앞부분>
#
#   TAURI_SIGNING_PRIVATE_KEY           업데이터 비밀키(`tauri signer generate` 가 만든 파일의 내용)
#   TAURI_SIGNING_PRIVATE_KEY_PASSWORD  그 키의 암호
#   TALKLOFT_UPDATER_PUBKEY             서명을 확인할 공개키. 시험 키로 만들 때만 준다. 기본은 앱에 든 것(tauri.conf.json)
#
# 비밀키가 없으면 아무것도 만들지 않고 0 으로 끝난다(업데이터 갈래 건너뜀). 암호만 있으면 실패한다(일부만 넣은 실수).
# 앱을 서명·공증할지는 부르는 쪽(scripts/macos-release-build.sh)이 정한다 — 이 스크립트는 받은 번들을 그대로 묶는다.
#
# 만드는 것(<내보낼 폴더> 안):
#   Talkloft_<판>_aarch64.app.tar.gz      번들(첫 경로 조각이 Talkloft.app — 업데이터가 그 아래를 번들 자리에 푼다)
#   Talkloft_<판>_aarch64.app.tar.gz.sig  minisign 서명(base64). 신뢰 주석에 `version:<판>` 이 든다(앱이 요구한다)
#   latest.json                           { version, notes, pub_date, platforms: { darwin-aarch64: { signature, url } } }
set -euo pipefail

if [[ $# -ne 4 ]]; then
  echo "usage: $0 <Talkloft.app> <version> <dist dir> <download base url>" >&2
  exit 2
fi
app="$1"
version="$2"
dist="$3"
base_url="${4%/}"

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if [[ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" ]]; then
  if [[ -n "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}" ]]; then
    echo "error: TAURI_SIGNING_PRIVATE_KEY_PASSWORD 는 있는데 TAURI_SIGNING_PRIVATE_KEY 가 없다." >&2
    exit 1
  fi
  echo "updater: TAURI_SIGNING_PRIVATE_KEY 가 없어 업데이터 산출물(.app.tar.gz·.sig·latest.json)을 만들지 않는다." >&2
  exit 0
fi
# `tauri signer sign` 은 암호가 없으면 묻는다(CI 에서 멈춘다). 빈 암호의 키는 쓰지 않는다.
if [[ -z "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD+set}" ]]; then
  echo "error: TAURI_SIGNING_PRIVATE_KEY 는 있는데 TAURI_SIGNING_PRIVATE_KEY_PASSWORD 가 없다." >&2
  exit 1
fi

if [[ "$(basename "$app")" != "Talkloft.app" || ! -x "$app/Contents/MacOS/talkloft-app" ]]; then
  echo "error: $app 은 Talkloft.app 번들이 아니다(Contents/MacOS/talkloft-app 이 없다)." >&2
  exit 1
fi
tauri="$repo_root/apps/desktop/ui/node_modules/.bin/tauri"
if [[ ! -x "$tauri" ]]; then
  echo "error: $tauri 가 없다. 먼저 저장소 루트에서 pnpm install 을 돌린다." >&2
  exit 1
fi

mkdir -p "$dist"
dist="$(cd "$dist" && pwd)"
tarball="$dist/Talkloft_${version}_aarch64.app.tar.gz"
rm -f "$tarball" "$tarball.sig" "$dist/latest.json"

# AppleDouble(._*)·확장 속성을 넣지 않는다. 서명은 번들 안 파일(_CodeSignature, 공증 표)에 있어 속성이 필요 없다.
COPYFILE_DISABLE=1 tar --no-mac-metadata --no-xattrs -czf "$tarball" -C "$(dirname "$app")" Talkloft.app
first="$(tar -tzf "$tarball" | head -n 1)"
if [[ "${first%%/*}" != "Talkloft.app" ]]; then
  echo "error: $tarball 의 첫 경로가 Talkloft.app 이 아니다($first)." >&2
  exit 1
fi

# 판을 서명에 묶는다(신뢰 주석 `version:`). 앱은 `requireSignedVersion` 이라 이것이 없거나 다르면 받지 않는다.
"$tauri" signer sign --app-version "$version" "$tarball" >/dev/null
if [[ ! -s "$tarball.sig" ]]; then
  echo "error: $tarball.sig 를 만들지 못했다." >&2
  exit 1
fi
# 앱이 할 검사를 올리기 전에 여기서 한다. 비밀키가 앱의 공개키와 짝이 아니어도 서명은 성공한다.
pubkey="${TALKLOFT_UPDATER_PUBKEY:-$(plutil -extract plugins.updater.pubkey raw -o - "$repo_root/apps/desktop/src-tauri/tauri.conf.json")}"
node "$repo_root/scripts/verify-updater-signature.mjs" "$tarball" "$tarball.sig" "$version" "$pubkey"
signature="$(tr -d '\n' <"$tarball.sig")"

# latest.json. 값은 node 로 JSON 문자열로 옮긴다(서명·주소에 따옴표가 들어도 깨지지 않게).
pub_date="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
url="$base_url/$(basename "$tarball")"
VERSION="$version" SIGNATURE="$signature" URL="$url" PUB_DATE="$pub_date" node -e '
  const e = process.env;
  const manifest = {
    version: e.VERSION,
    notes: "Talkloft " + e.VERSION,
    pub_date: e.PUB_DATE,
    platforms: { "darwin-aarch64": { signature: e.SIGNATURE, url: e.URL } },
  };
  process.stdout.write(JSON.stringify(manifest, null, 2) + "\n");
' >"$dist/latest.json"

echo "updater: $(basename "$tarball"), $(basename "$tarball").sig, latest.json (url: $url)"
