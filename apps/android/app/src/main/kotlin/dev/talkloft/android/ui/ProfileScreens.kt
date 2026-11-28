package dev.talkloft.android.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Checkbox
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import dev.talkloft.android.R
import dev.talkloft.android.bridge.Talkloft
import dev.talkloft.ffi.ProfileView
import dev.talkloft.ffi.ReplacementInput
import dev.talkloft.ffi.SettingValue
import kotlinx.coroutines.launch

/** 프로필 한 줄 아래의 표시(D-75 「프로필」·D-73·D-74). */
@Composable
fun ProfileFlags(p: ProfileView) {
    if (p.localStt) Hint(stringResource(R.string.profile_local_stt))
    if (p.integratedWithoutRelay) Hint(stringResource(R.string.profile_integrated_no_relay))
    else if (p.integrated) Hint(stringResource(R.string.profile_integrated))
    if (p.hasWindowTitle) Hint(stringResource(R.string.profile_window_title))
}

/**
 * 프로필(D-75 「Android 의 프로필 화면」): 목록, 켜기·끄기, `default` 고르기, 이 기기에서 받아쓸 수 없는 프로필·통합 처리 표시.
 * 말투·지시문·STT·LLM 칸 편집은 없다(데스크톱에서 고치고 동기화로 받는다).
 */
@Composable
fun ProfilesScreen(talkloft: Talkloft, onBack: () -> Unit, onOpen: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    var version by remember { mutableIntStateOf(0) }
    val profiles = remember(version) { runCatching { talkloft.profiles() }.getOrDefault(emptyList()) }
    var message by remember { mutableStateOf<Message?>(null) }
    fun run(block: suspend () -> Unit) {
        scope.launch {
            runCatching { block() }.onSuccess { message = null; version++ }.onFailure { message = errorMessage(it) }
        }
    }
    ScreenFrame(stringResource(R.string.screen_profiles), onBack) {
        Hint(stringResource(R.string.profiles_hint))
        for (p in profiles) {
            Column(Modifier.testTag("profile_${p.id}")) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    RadioButton(
                        selected = p.isDefault,
                        onClick = { if (!p.isDefault) run { talkloft.setDefaultProfile(p.id) } },
                        modifier = Modifier.testTag("profile_default_${p.id}"),
                    )
                    TextButton(onClick = { onOpen(p.id) }, modifier = Modifier.weight(1f).testTag("profile_open_${p.id}")) {
                        Text(p.name)
                    }
                }
                // 끄면 enabled: false 를, 켜면 키를 지운다(기본값이 켜짐 — onboarding.md 「프로필」과 같은 쓰기).
                SwitchRow(stringResource(R.string.profile_enabled), p.enabled, tag = "profile_enabled_${p.id}") { on ->
                    run { if (on) talkloft.removeProfileKey(p.id, "enabled") else talkloft.setProfileKey(p.id, "enabled", SettingValue.Bool(false)) }
                }
                if (p.androidPackages.isNotEmpty()) Hint(p.androidPackages.joinToString(", "))
                ProfileFlags(p)
            }
        }
        Hint(stringResource(R.string.profiles_default_hint))
        MessageLine(message, error = true)
    }
}

/** 한 프로필의 대상 앱(`match.android_package`): 설치된 앱에서 고르기·패키지 직접 넣기·빼기. 목록 순서 = 매칭 순서. */
@Composable
fun ProfileScreen(talkloft: Talkloft, env: AppEnv, id: String, onBack: () -> Unit) {
    val scope = rememberCoroutineScope()
    var version by remember { mutableIntStateOf(0) }
    val profile = remember(version) { runCatching { talkloft.profiles() }.getOrDefault(emptyList()).firstOrNull { it.id == id } }
    var message by remember { mutableStateOf<Message?>(null) }
    var manual by remember { mutableStateOf("") }
    var picking by remember { mutableStateOf(false) }
    // 런처 앱 목록은 고르기를 연 때 한 번 읽는다. 로그에 남기지 않는다(D-75).
    val apps = remember(picking) { if (picking) env.device.launcherApps() else emptyList() }
    ScreenFrame(profile?.name ?: id, onBack) {
        if (profile == null) {
            MessageLine(Message(R.string.err_no_profile), error = true)
            return@ScreenFrame
        }
        ProfileFlags(profile)
        SectionTitle(stringResource(R.string.profile_apps))
        fun write(next: List<String>) {
            scope.launch {
                runCatching {
                    if (next.isEmpty()) talkloft.removeProfileKey(id, "match.android_package")
                    else talkloft.setProfileKey(id, "match.android_package", SettingValue.TextList(next))
                }.onSuccess { message = null; version++ }.onFailure { message = errorMessage(it) }
            }
        }
        if (profile.androidPackages.isEmpty()) Hint(stringResource(R.string.profile_no_apps))
        for (pkg in profile.androidPackages) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(pkg, modifier = Modifier.weight(1f))
                TextButton(onClick = { write(profile.androidPackages - pkg) }, modifier = Modifier.testTag("profile_remove_$pkg")) {
                    Text(stringResource(R.string.action_remove))
                }
            }
        }
        TextRow(stringResource(R.string.profile_package), manual, tag = "profile_package", keyboard = KeyboardType.Ascii) { manual = it.trim() }
        ActionButton(stringResource(R.string.action_add), tag = "profile_add_package", enabled = manual.isNotEmpty()) {
            if (!isPackageName(manual)) {
                message = Message(R.string.err_package_name)
            } else if (manual !in profile.androidPackages) {
                write(profile.androidPackages + manual)
                manual = ""
            }
        }
        OutlinedButton(onClick = { picking = !picking }, modifier = Modifier.testTag("profile_pick")) {
            Text(stringResource(R.string.profile_pick_apps))
        }
        if (picking) {
            for (app in apps) {
                val on = app.packageName in profile.androidPackages
                Row(
                    Modifier.toggleable(value = on, onValueChange = { c ->
                        write(if (c) profile.androidPackages + app.packageName else profile.androidPackages - app.packageName)
                    }),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Checkbox(checked = on, onCheckedChange = null)
                    Column {
                        Text(app.label)
                        Hint(app.packageName)
                    }
                }
            }
        }
        MessageLine(message, error = true)
    }
}

/** 사전(D-68 사전 화면의 칸을 세로로): 용어 더하기·지우기, 치환 규칙 더하기·지우기. 동기화된다. */
@Composable
fun DictionaryScreen(talkloft: Talkloft, onBack: () -> Unit) {
    val scope = rememberCoroutineScope()
    var version by remember { mutableIntStateOf(0) }
    val dict = remember(version) { runCatching { talkloft.dictionary() }.getOrNull() }
    var term by remember { mutableStateOf("") }
    var pattern by remember { mutableStateOf("") }
    var to by remember { mutableStateOf("") }
    var regex by remember { mutableStateOf(false) }
    var particles by remember { mutableStateOf(true) }
    var message by remember { mutableStateOf<Message?>(null) }
    fun run(block: suspend () -> Unit) {
        scope.launch { runCatching { block() }.onSuccess { message = null; version++ }.onFailure { message = errorMessage(it) } }
    }
    ScreenFrame(stringResource(R.string.screen_dictionary), onBack) {
        Hint(stringResource(R.string.dict_synced))
        SectionTitle(stringResource(R.string.dict_terms))
        for (t in dict?.terms.orEmpty()) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(t, modifier = Modifier.weight(1f))
                TextButton(onClick = { run { talkloft.removeTerm(t) } }, modifier = Modifier.testTag("dict_remove_term_$t")) {
                    Text(stringResource(R.string.action_remove))
                }
            }
        }
        TextRow(stringResource(R.string.dict_term), term, tag = "dict_term", keyboard = KeyboardType.Text) { term = it }
        ActionButton(stringResource(R.string.action_add), tag = "dict_add_term", enabled = term.isNotBlank()) {
            val t = term.trim()
            term = ""
            run { talkloft.addTerm(t) }
        }
        SectionTitle(stringResource(R.string.dict_replacements))
        for (r in dict?.replacements.orEmpty()) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("${r.pattern} → ${r.to}" + if (r.regex) " (regex)" else "", modifier = Modifier.weight(1f))
                TextButton(onClick = { run { talkloft.removeReplacement(r.pattern) } }, modifier = Modifier.testTag("dict_remove_rep_${r.pattern}")) {
                    Text(stringResource(R.string.action_remove))
                }
            }
        }
        TextRow(stringResource(R.string.dict_pattern), pattern, tag = "dict_pattern", keyboard = KeyboardType.Text) { pattern = it }
        TextRow(stringResource(R.string.dict_to), to, tag = "dict_to", keyboard = KeyboardType.Text) { to = it }
        SwitchRow(stringResource(R.string.dict_regex), regex) { regex = it }
        SwitchRow(stringResource(R.string.dict_particles), particles) { particles = it }
        ActionButton(stringResource(R.string.action_add), tag = "dict_add_rep", enabled = pattern.isNotBlank()) {
            val input = ReplacementInput(pattern.trim(), to, regex, particles)
            pattern = ""
            to = ""
            run { talkloft.putReplacement(input) }
        }
        MessageLine(message, error = true)
    }
}
