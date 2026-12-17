package dev.talkloft.android.ui

import android.content.SharedPreferences

/** Android 첫 실행 여섯 단계(D-75 「제공자·첫 실행·화면」). */
enum class OnboardingStep {
    DATA,
    KEYBOARD,
    MIC,
    PROCESSING,
    SYNC,
    TRY,
}

enum class StepRecord { DONE, SKIPPED }

/** 안내 모드(onboarding.md 「준비 상태와 다시 실행」): 전체, 또는 빠진 항목만. */
enum class OnboardingMode { FULL, MISSING_ONLY }

/**
 * 단계 기록(데스크톱 `onboarding.json` 의 Android 꼴). 규칙은 데스크톱 D-23 과 같다: 마치지 않은 실행은 기록 없는 첫 단계부터,
 * 모두 기록됐으면 마지막 단계. 「나중에 하기」는 닫기만 하고 기록을 바꾸지 않는다. 모드는 상태를 처음 만들 때 정한다 — 이번
 * 실행에서 설정 DB 를 새로 만들었으면 전체, 아니면(다른 데서 옮겨 온 데이터 등) 빠진 항목만.
 */
data class OnboardingState(
    val mode: OnboardingMode,
    val completed: Boolean,
    val records: Map<OnboardingStep, StepRecord>,
) {
    fun record(step: OnboardingStep, record: StepRecord) = copy(records = records + (step to record))

    companion object {
        fun fresh(settingsCreated: Boolean) = OnboardingState(
            mode = if (settingsCreated) OnboardingMode.FULL else OnboardingMode.MISSING_ONLY,
            completed = false,
            records = emptyMap(),
        )
    }
}

/** 지금 보일 단계 목록. 이미 된 키보드·마이크 단계는 건너뛴다(D-75). 동기화(선택)는 전체 안내에만 있다. */
fun visibleSteps(
    mode: OnboardingMode,
    keyboardEnabled: Boolean,
    micGranted: Boolean,
    hasStt: Boolean,
    syncAvailable: Boolean = SYNC_STEP_AVAILABLE,
): List<OnboardingStep> = OnboardingStep.entries.filter { step ->
    when (step) {
        OnboardingStep.DATA, OnboardingStep.TRY -> mode == OnboardingMode.FULL
        OnboardingStep.KEYBOARD -> !keyboardEnabled
        OnboardingStep.MIC -> !micGranted
        OnboardingStep.PROCESSING -> mode == OnboardingMode.FULL || !hasStt
        OnboardingStep.SYNC -> syncAvailable && mode == OnboardingMode.FULL
    }
}

/** 단계가 끝났는지 볼 때 쓰는 것. 화면이 연 때와 시스템 설정에서 돌아온 때, 단계 안에서 저장한 때 다시 읽는다. */
data class StepFacts(
    val keyboardEnabled: Boolean,
    val micGranted: Boolean,
    val hasStt: Boolean,
    val syncConnected: Boolean,
)

/**
 * 그 단계가 끝났는가 — 끝났을 때만 「다음」으로 간다. 끝나야 하는 단계(키보드 켜기·마이크 권한·처리 방식·동기화)는 그 상태를
 * 보고, 끝나지 않았으면 「건너뛰기」(D-75 「첫 실행 안내」 표의 「건너뛰면」)로만 넘어간다. 안내만 하는 단계(데이터가 가는 곳·
 * 해 보기)는 늘 끝난 것으로 본다 — 해 보기를 성공에 묶으면 키보드를 건너뛴 사람이 안내를 마칠 길이 없다.
 */
fun stepDone(step: OnboardingStep, facts: StepFacts): Boolean = when (step) {
    OnboardingStep.DATA, OnboardingStep.TRY -> true
    OnboardingStep.KEYBOARD -> facts.keyboardEnabled
    OnboardingStep.MIC -> facts.micGranted
    OnboardingStep.PROCESSING -> facts.hasStt
    OnboardingStep.SYNC -> facts.syncConnected
}

/** 열 단계: 보이는 단계 가운데 기록 없는 첫 단계, 모두 기록됐으면 마지막. */
fun firstOpenStep(steps: List<OnboardingStep>, state: OnboardingState): OnboardingStep? =
    steps.firstOrNull { it !in state.records } ?: steps.lastOrNull()

/** 첫 실행을 열어야 하는가(앱을 열 때). 마쳤으면 열지 않고, 빠진 항목만인데 빠진 것이 없으면 열지 않는다. */
fun shouldOpenOnboarding(state: OnboardingState, steps: List<OnboardingStep>): Boolean =
    !state.completed && steps.isNotEmpty()

/** 동기화 단계(D-71 QR). D-75 작업 E 가 동기화 화면과 함께 켰다. */
const val SYNC_STEP_AVAILABLE = true

/**
 * 단계 기록을 SharedPreferences 에 둔다(백업은 매니페스트가 끈다 — D-75 「백업」). 내용은 단계 이름과 기록뿐이다.
 */
class OnboardingStore(private val prefs: SharedPreferences) {
    fun load(): OnboardingState? {
        val mode = prefs.getString(KEY_MODE, null) ?: return null
        return OnboardingState(
            mode = runCatching { OnboardingMode.valueOf(mode) }.getOrDefault(OnboardingMode.FULL),
            completed = prefs.getBoolean(KEY_COMPLETED, false),
            records = OnboardingStep.entries.mapNotNull { step ->
                prefs.getString(KEY_STEP + step.name, null)
                    ?.let { runCatching { StepRecord.valueOf(it) }.getOrNull() }
                    ?.let { step to it }
            }.toMap(),
        )
    }

    /** 없으면 [OnboardingState.fresh] 로 만들어 바로 남긴다(설정 DB 를 새로 만든 실행이 시작할 때 만든다 — D-23). */
    fun loadOrCreate(settingsCreated: Boolean): OnboardingState =
        load() ?: OnboardingState.fresh(settingsCreated).also(::save)

    fun save(state: OnboardingState) {
        val e = prefs.edit().clear()
            .putString(KEY_MODE, state.mode.name)
            .putBoolean(KEY_COMPLETED, state.completed)
        for ((step, record) in state.records) e.putString(KEY_STEP + step.name, record.name)
        e.apply()
    }

    companion object {
        const val PREFS = "onboarding"
        private const val KEY_MODE = "mode"
        private const val KEY_COMPLETED = "completed"
        private const val KEY_STEP = "step."
    }
}
