import type { Messages } from "../ko/index.ts";
import { common } from "./common.ts";
import { errors } from "./errors.ts";
import { frame } from "./settings/frame.ts";
import { home } from "./settings/home.ts";
import { prefs } from "./settings/prefs.ts";

// 영어 사전. 영역 파일마다 `satisfies Messages["<영역>"]` 로 원본(`ko/`)과 같은 꼴을 강제한다.

export const en = { common, errors, frame, home, prefs } satisfies Messages;
