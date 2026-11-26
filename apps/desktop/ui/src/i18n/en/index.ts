import type { Messages } from "../ko/index.ts";
import { common } from "./common.ts";
import { errors } from "./errors.ts";
import { frame } from "./settings/frame.ts";
import { home } from "./settings/home.ts";
import { keys } from "./settings/keys.ts";
import { prefs } from "./settings/prefs.ts";
import { transfer } from "./settings/transfer.ts";
import { troubleshoot } from "./settings/troubleshoot.ts";
import { dictionary } from "./settings/dictionary.ts";

// 영어 사전. 영역 파일마다 `satisfies Messages["<영역>"]` 로 원본(`ko/`)과 같은 꼴을 강제한다.

export const en = { common, dictionary, errors, frame, home, keys, prefs, transfer, troubleshoot } satisfies Messages;
