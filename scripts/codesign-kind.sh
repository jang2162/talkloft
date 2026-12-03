#!/usr/bin/env bash
# `codesign -dvv <번들>` 의 출력(표준 입력)으로 서명 종류를 판정해 한 낱말로 출력한다(distribution.md 「자동 업데이트 산출물」).
#
#   codesign -dvv Talkloft.app 2>&1 | scripts/codesign-kind.sh
#
#   developer_id  첫 Authority 가 「Developer ID Application: …」(인증서 체인의 잎)
#   adhoc         임시 서명(`Signature=adhoc`)
#   other         그 밖(서명 없음, Apple Development 등 다른 인증서, 읽지 못함)
#
# `-dv` 가 아니라 `-dvv` 의 출력을 줘야 한다 — `-dv` 는 Authority 줄을 내지 않아 Developer ID 서명도 other 가 된다.
set -euo pipefail

info="$(cat)"
if grep -q '^Signature=adhoc' <<<"$info"; then
  echo adhoc
elif [[ "$(grep -m 1 '^Authority=' <<<"$info" || true)" == "Authority=Developer ID Application: "* ]]; then
  echo developer_id
else
  echo other
fi
