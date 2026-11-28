import { common } from "./common.ts";
import { errors } from "./errors.ts";
import { fieldErrors } from "./fieldErrors.ts";
import { frame } from "./settings/frame.ts";
import { home } from "./settings/home.ts";
import { keys } from "./settings/keys.ts";
import { prefs } from "./settings/prefs.ts";
import { transfer } from "./settings/transfer.ts";
import { troubleshoot } from "./settings/troubleshoot.ts";
import { dictionary } from "./settings/dictionary.ts";
import { profileNames } from "./profileNames.ts";
import { history } from "./settings/history.ts";
import { stats } from "./settings/stats.ts";
import { profiles } from "./settings/profiles.ts";
import { playground } from "./settings/playground.ts";
import { onboarding } from "./settings/onboarding.ts";
import { relay } from "./settings/relay.ts";
import { sync } from "./settings/sync.ts";

// 원본 사전(한국어). 영역마다 파일 하나다(`settings/*.ts`, 뒤 작업이 `pill.ts`·`preview.ts`·`notice.ts` 를 더한다).
// `Messages` 는 이 꼴에서 만든 타입이라 `en/` 에 키가 빠지거나 함수 인자가 다르면 `tsc` 가 막는다.

export const ko = { common, dictionary, errors, fieldErrors, frame, history, home, keys, onboarding, playground, prefs, profileNames, profiles, relay, stats, sync, transfer, troubleshoot };

export type Messages = typeof ko;
