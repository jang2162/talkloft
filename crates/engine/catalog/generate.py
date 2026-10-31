#!/usr/bin/env python3
"""talkloft 모델 카탈로그(catalog.json)를 Handy 카탈로그에서 골라 만든다 (models.md 「카탈로그」, D-22).

    python3 -I crates/engine/catalog/generate.py <Handy catalog.json> <Handy 커밋> > crates/engine/catalog/catalog.json

Handy 카탈로그는 Handy 저장소의 src-tauri/src/catalog/catalog.json 이다. 받은 저장소는 읽기만 하고 그 안의
스크립트를 실행하지 않는다. 저장소를 통째로 받지 않아도 된다: 그 커밋의 파일 하나
(https://raw.githubusercontent.com/cjpais/Handy/<Handy 커밋>/src-tauri/src/catalog/catalog.json)만 받아 쓴다.
생성기를 고쳐 돌리기 전에 고치지 않은 생성기의 출력이 커밋된 catalog.json 과 같은지 먼저 본다. 만든 파일은 커밋하고 talkloft-engine 이 실행 파일에 넣는다(include_str!).
네트워크를 쓰지 않는다: 해시는 Handy 카탈로그의 것을 그대로 옮기고, 해시가 없는 파일은 넣지 않는다.
"""

import json
import sys

# 카탈로그의 모델(models.md 「카탈로그」). recommended 는 D-44 대로다: Qwen3-ASR-1.7B 가 기본, whisper-small 이
# 저사양 대체이고, whisper-large-v3-turbo 는 고를 수 있게만 두고 비운다.
MODELS = {
    "whisper-large-v3-turbo": {"repo": "handy-computer/whisper-large-v3-turbo-gguf", "recommended": None},
    "Qwen3-ASR-1.7B": {"repo": "handy-computer/Qwen3-ASR-1.7B-gguf", "recommended": "default"},
    "whisper-small": {"repo": "handy-computer/whisper-small-gguf", "recommended": "low_spec"},
}

# models.md 「카탈로그」 표의 크기가 Q8_0 기준이다. Handy 는 Qwen3-ASR-1.7B 의 기본을 Q5_K_M 으로 두지만 따르지 않는다.
DEFAULT_QUANT = "Q8_0"

# 용어 목록·문맥 프롬프트 지원(D-04 「다른 결정에 주는 영향」). 실제 지원 여부는 모델을 올린 뒤 엔진이 다시 확인한다.
FAMILY_CAPABILITIES = {
    "whisper": {"vocabulary": True, "context_prompt": True},
    "qwen3": {"vocabulary": True, "context_prompt": True},
}


def is_hex(value, length):
    return isinstance(value, str) and len(value) == length and all(c in "0123456789abcdef" for c in value)


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    path, handy_commit = sys.argv[1], sys.argv[2]
    if not is_hex(handy_commit, 40):
        sys.exit("Handy 커밋은 40자 해시 전체로 준다")
    with open(path, encoding="utf-8") as f:
        handy = json.load(f)

    by_repo = {m["id"]: m for m in handy["models"]}
    models = []
    for model_id, wanted in MODELS.items():
        source = by_repo.get(wanted["repo"])
        if source is None:
            sys.exit(f"{wanted['repo']} 가 Handy 카탈로그에 없다")
        if not is_hex(source["revision"], 40):
            sys.exit(f"{model_id}: 리비전이 커밋 해시가 아니다: {source['revision']}")
        files = [
            {
                "quant": f["quant"],
                "filename": f["filename"],
                "size_bytes": f["size_bytes"],
                "sha256": f["sha256"],
            }
            for f in source["files"]
            if is_hex(f.get("sha256"), 64) and f.get("size_bytes", 0) > 0
        ]
        if not any(f["quant"] == DEFAULT_QUANT for f in files):
            sys.exit(f"{model_id}: {DEFAULT_QUANT} 파일(해시 포함)이 없다")
        models.append(
            {
                "id": model_id,
                "name": source["name"],
                "repo": source["id"],
                "revision": source["revision"],
                "license": source["license"],
                "languages": source["languages"],
                "capabilities": FAMILY_CAPABILITIES[source["family"]],
                "recommended": wanted["recommended"],
                "default_quant": DEFAULT_QUANT,
                "files": files,
            }
        )

    catalog = {
        "catalog_version": 1,
        "source": {
            "handy_commit": handy_commit,
            "handy_catalog_generated_at": handy["generated_at"],
        },
        "models": models,
    }
    json.dump(catalog, sys.stdout, ensure_ascii=False, indent=2)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
