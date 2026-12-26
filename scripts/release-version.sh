#!/usr/bin/env bash
# 앱 버전과 릴리스 태그의 꼴을 보고, prerelease 인지(`true`·`false`)를 출력한다(distribution.md 「출시 빌드 과정」).
#
#   scripts/release-version.sh <앱 버전> [태그]
#
# 받는 꼴은 정식 `0.x.y` 와 시험 `0.x.y-preview.N` 둘뿐이다. 태그를 주면 `v<앱 버전>` 과 같아야 한다. 시험 버전을 prerelease 로
# 내지 않으면 GitHub 의 `releases/latest` 가 그것을 가리켜, 정식 채널의 모든 앱이 시험 버전을 받는다.
set -euo pipefail

if [[ $# -lt 1 || $# -gt 2 ]]; then
  echo "usage: $0 <app version> [tag]" >&2
  exit 2
fi
version="$1"
number='(0|[1-9][0-9]*)'
if ! [[ "$version" =~ ^0\.$number\.$number(-preview\.$number)?$ ]]; then
  echo "error: 버전 꼴이 0.x.y 나 0.x.y-preview.N 이 아니다: $version" >&2
  exit 1
fi
if [[ $# -eq 2 && "$2" != "v$version" ]]; then
  echo "error: 태그 $2 가 앱 버전 v$version 과 다르다." >&2
  exit 1
fi
if [[ "$version" == *-preview.* ]]; then echo true; else echo false; fi
