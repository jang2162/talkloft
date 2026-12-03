import type { Messages } from "../ko/index.ts";
import { common } from "./common.ts";
import { errors } from "./errors.ts";
import { fieldErrors } from "./fieldErrors.ts";
import { frame } from "./settings/frame.ts";
import { home } from "./settings/home.ts";
import { keys } from "./settings/keys.ts";
import { prefs } from "./settings/prefs.ts";
import { transfer } from "./settings/transfer.ts";
import { troubleshoot } from "./settings/troubleshoot.ts";
import { about } from "./settings/about.ts";
import { dictionary } from "./settings/dictionary.ts";
import { profileNames } from "./profileNames.ts";
import { history } from "./settings/history.ts";
import { stats } from "./settings/stats.ts";
import { profiles } from "./settings/profiles.ts";
import { playground } from "./settings/playground.ts";
import { onboarding } from "./settings/onboarding.ts";
import { relay } from "./settings/relay.ts";
import { sync } from "./settings/sync.ts";
import { notice } from "./notice.ts";
import { pill } from "./pill.ts";
import { preview } from "./preview.ts";

// 영어 사전. 영역 파일마다 `satisfies Messages["<영역>"]` 로 원본(`ko/`)과 같은 꼴을 강제한다.

export const en = { about, common, dictionary, errors, fieldErrors, frame, history, home, keys, notice, onboarding, pill, playground, prefs, preview, profileNames, profiles, relay, stats, sync, transfer, troubleshoot } satisfies Messages;
