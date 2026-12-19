#!/usr/bin/env bash
# macOS 개발 빌드: Talkloft.app(앱 + CLI)을 만들고 고정 인증서로 서명한다.
#
# macOS는 접근성·마이크 권한을 서명 정보에 묶어 기억한다. 임시 서명(-)은 빌드마다
# 서명 정보가 바뀌어 다시 빌드할 때마다 권한을 새로 줘야 할 수 있다(distribution.md
# 「개발 빌드: 권한이 풀리지 않게 하기」). 그래서 TALKLOFT_SIGNING_IDENTITY 로 고정 인증서를 고른다.
#
#   TALKLOFT_SIGNING_IDENTITY  키체인의 코드 서명 인증서 이름 또는 SHA-1 해시.
#                              없으면 임시 서명으로 빌드하고 경고만 낸다.
#
# 인증서는 이 스크립트가 만들지 않는다. 한 번만 직접 만든다.
#   키체인 접근 → 메뉴 「키체인 접근 → 인증서 지원 → 인증서 생성…」
#   이름: talkloft local signing, 신원 유형: 자체 서명 루트, 인증서 유형: 코드 서명
#   확인: security find-identity -p codesigning
# 대안은 Xcode에 Apple ID를 넣고 받는 무료 「Apple Development」 인증서다.
#
# 결과: target/debug/bundle/macos/Talkloft.app (CLI는 Contents/MacOS/talkloft)
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "error: macOS 전용 스크립트다." >&2
  exit 1
fi

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

# 루트 node_modules 가 작업 공간 설정 전의 것이면 ui 패키지에 tauri 가 없어 번들 단계에서야
# `sh: tauri: command not found` 로 멈춘다. cargo build 를 기다리기 전에 알린다.
if [[ ! -x apps/desktop/ui/node_modules/.bin/tauri ]]; then
  echo "error: apps/desktop/ui/node_modules/.bin/tauri 가 없다." >&2
  echo "       먼저 저장소 루트에서 pnpm install 을 돌린다." >&2
  exit 1
fi

identity="${TALKLOFT_SIGNING_IDENTITY:-}"
if [[ -n "$identity" ]]; then
  # -v 를 붙이지 않는다. 자체 서명 루트 인증서는 신뢰 설정에 따라 「유효」 목록에서
  # 빠질 수 있지만 codesign 은 그대로 쓸 수 있다. 쓸 수 없으면 아래 codesign 이 실패한다.
  if ! security find-identity -p codesigning | grep -qF -- "$identity"; then
    echo "error: TALKLOFT_SIGNING_IDENTITY='$identity' 인 코드 서명 인증서가 키체인에 없다." >&2
    echo "       security find-identity -p codesigning 로 이름을 확인하거나, 이 스크립트 맨 위 안내대로 만든다." >&2
    exit 1
  fi
  sign_with="$identity"
else
  echo "warning: TALKLOFT_SIGNING_IDENTITY 가 없어 임시 서명(-)으로 빌드한다." >&2
  echo "warning: 접근성 권한이 다시 필요할 수 있음." >&2
  sign_with="-"
fi

cargo build -p talkloft
# Tauri 번들러가 스스로 서명하지 않게 한다. 서명은 CLI를 넣은 뒤 아래에서 한 번에 한다.
env -u APPLE_SIGNING_IDENTITY -u APPLE_CERTIFICATE \
  pnpm --dir apps/desktop/ui bundle --debug --bundles app

app="target/debug/bundle/macos/Talkloft.app"
# 사용 문구가 없으면 macOS는 마이크 요청 창을 띄우지 않고 조용히 막는다(소스: apps/desktop/src-tauri/Info.plist).
if ! /usr/libexec/PlistBuddy -c 'Print :NSMicrophoneUsageDescription' "$app/Contents/Info.plist" >/dev/null 2>&1; then
  echo "error: $app/Contents/Info.plist 에 NSMicrophoneUsageDescription 이 없다." >&2
  exit 1
fi
cp target/debug/talkloft "$app/Contents/MacOS/talkloft"

# 안쪽 실행 파일부터 서명하고 번들을 마지막에 서명한다(--deep 은 쓰지 않는다).
# 식별자를 고정한다. 정하지 않으면 임시 서명 때 해시가 붙은 이름이 되어 빌드마다 바뀐다.
codesign --force --timestamp=none --identifier dev.talkloft.cli --sign "$sign_with" "$app/Contents/MacOS/talkloft"
codesign --force --timestamp=none --sign "$sign_with" "$app"
codesign --verify --strict "$app"

echo "built: $app (signed with: $sign_with)"
