package io.bridge.app.ui.screens

import android.text.format.Formatter
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.DarkMode
import androidx.compose.material.icons.filled.LightMode
import androidx.compose.material.icons.filled.Security
import androidx.compose.material.icons.filled.SettingsBrightness
import androidx.compose.material.icons.filled.SystemUpdate
import androidx.compose.material.icons.filled.WorkspacePremium
import androidx.compose.material3.Checkbox
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.bridge.app.R
import io.bridge.app.model.UiAppState
import io.bridge.app.model.UiUpdateStatus
import io.bridge.app.ui.components.HintBubble
import io.bridge.app.ui.components.HintTailPosition
import io.bridge.app.ui.theme.BridgeThemeMode
import io.bridge.app.ui.theme.BridgeThemeTokens
import io.bridge.app.ui.theme.HoneyButton
import io.bridge.app.ui.theme.InkOutlinedButton
import io.bridge.app.ui.theme.SkyInkCard
import io.bridge.app.ui.theme.StatusPill

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SettingsScreen(
    state: UiAppState,
    onThemeModeChanged: (BridgeThemeMode) -> Unit,
    onActivateLicense: (String) -> Unit,
    onClearLicense: () -> Unit,
    onStateCommand: (String) -> Unit,
    onHideNameChanged: (Boolean) -> Unit,
    onConfirmIncomingChanged: (Boolean) -> Unit,
    onAutoSyncClipboardChanged: (Boolean) -> Unit,
    onDeviceNameChanged: (String) -> Unit,
    onSaveProfile: (String, Boolean) -> Unit,
    onForgetProfile: (String) -> Unit,
    onAutoCheckUpdatesChanged: (Boolean) -> Unit = {},
    onCheckForUpdates: () -> Unit = {},
    onInstallUpdate: (UiUpdateStatus.Ready) -> Unit = {},
    onSkipUpdateVersion: (String) -> Unit = {},
    onOpenInstallPermissionSettings: () -> Unit = {},
) {
    val palette = BridgeThemeTokens.palette
    val context = LocalContext.current
    var nameDraft by remember(state.status.name) { mutableStateOf(state.status.name) }
    var profileName by remember { mutableStateOf("") }
    var profileAutoJoin by remember { mutableStateOf(true) }
    var licenseKeyDraft by remember { mutableStateOf("") }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // Appearance (Day Sky / Dusk Hive / System)
        SkyInkCard(modifier = Modifier.fillMaxWidth()) {
            Text(
                text = stringResource(R.string.settings_appearance_title),
                style = MaterialTheme.typography.titleSmall,
            )
            Spacer(Modifier.height(8.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                val themeOptions = listOf(
                    Triple(BridgeThemeMode.DaySky, R.string.settings_theme_day_sky, Icons.Filled.LightMode),
                    Triple(BridgeThemeMode.DuskHive, R.string.settings_theme_dusk_hive, Icons.Filled.DarkMode),
                    Triple(BridgeThemeMode.System, R.string.settings_theme_system, Icons.Filled.SettingsBrightness),
                )
                themeOptions.forEach { (mode, labelRes, icon) ->
                    FilterChip(
                        selected = state.themeMode == mode,
                        onClick = { onThemeModeChanged(mode) },
                        leadingIcon = { Icon(icon, contentDescription = null, modifier = Modifier.size(16.dp)) },
                        label = { Text(stringResource(labelRes)) },
                        colors = FilterChipDefaults.filterChipColors(
                            selectedContainerColor = palette.honey,
                            selectedLabelColor = palette.onHoney,
                            selectedLeadingIconColor = palette.onHoney,
                            containerColor = palette.card,
                            labelColor = palette.textPrimary,
                        ),
                        border = FilterChipDefaults.filterChipBorder(
                            enabled = true,
                            selected = state.themeMode == mode,
                            borderColor = palette.border,
                            selectedBorderColor = palette.border,
                            borderWidth = 1.2.dp,
                            selectedBorderWidth = 1.5.dp,
                        ),
                        modifier = Modifier.testTag("theme_${mode.key}"),
                    )
                }
            }
        }

        // License & Plan (Free / Pro Trial / Pro / Team)
        SkyInkCard(
            warm = true,
            modifier = Modifier
                .fillMaxWidth()
                .testTag("license_card"),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        imageVector = Icons.Filled.WorkspacePremium,
                        contentDescription = null,
                        tint = palette.amber,
                    )
                    Text(
                        text = stringResource(R.string.settings_license_title),
                        style = MaterialTheme.typography.titleSmall,
                    )
                }
                val tierLabel = when (state.license.tier) {
                    "pro" -> stringResource(R.string.settings_license_tier_pro)
                    "team" -> stringResource(R.string.settings_license_tier_team)
                    "trial" -> stringResource(R.string.settings_license_tier_trial, state.license.trialDaysLeft)
                    else -> stringResource(R.string.settings_license_tier_free)
                }
                StatusPill(
                    label = tierLabel,
                    dotColor = if (state.license.active) palette.online else palette.amber,
                    backgroundColor = if (state.license.active) palette.honey else palette.card,
                    textColor = if (state.license.active) palette.onHoney else palette.textPrimary,
                )
            }
            Spacer(Modifier.height(8.dp))
            state.license.holder?.takeIf { it.isNotBlank() }?.let { holder ->
                Text(
                    text = stringResource(R.string.settings_license_holder, holder),
                    style = MaterialTheme.typography.bodySmall,
                    color = palette.textPrimary,
                )
            }
            Text(
                text = if (state.license.maxDevices == 0) {
                    stringResource(R.string.settings_license_devices_unlimited)
                } else {
                    stringResource(R.string.settings_license_devices_limit, state.license.maxDevices)
                },
                style = MaterialTheme.typography.bodySmall,
                color = palette.textMuted,
            )
            if (state.license.expired) {
                Spacer(Modifier.height(8.dp))
                HintBubble(
                    text = stringResource(R.string.settings_license_expired_hint),
                    icon = Icons.Filled.WorkspacePremium,
                    tailPosition = HintTailPosition.TopStart,
                )
            }
            Spacer(Modifier.height(8.dp))
            OutlinedTextField(
                value = licenseKeyDraft,
                onValueChange = { licenseKeyDraft = it },
                label = { Text(stringResource(R.string.settings_license_key_label)) },
                singleLine = true,
                modifier = Modifier
                    .fillMaxWidth()
                    .testTag("license_key_input"),
            )
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                HoneyButton(
                    onClick = {
                        onActivateLicense(licenseKeyDraft.trim())
                        licenseKeyDraft = ""
                    },
                    enabled = licenseKeyDraft.isNotBlank() && !state.busy,
                    modifier = Modifier.testTag("license_activate_btn"),
                ) {
                    Text(stringResource(R.string.settings_license_activate))
                }
                if (state.license.tier == "pro" || state.license.tier == "team" || state.license.expired) {
                    InkOutlinedButton(
                        onClick = onClearLicense,
                        enabled = !state.busy,
                        modifier = Modifier.testTag("license_clear_btn"),
                    ) {
                        Text(stringResource(R.string.settings_license_clear))
                    }
                }
            }
        }

        // Updates card (resumable % + MB, release notes, Skip version, Unknown Sources bubble)
        SkyInkCard(
            modifier = Modifier
                .fillMaxWidth()
                .testTag("updates_card"),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(
                    imageVector = Icons.Filled.SystemUpdate,
                    contentDescription = null,
                    tint = palette.amber,
                )
                Text(
                    text = stringResource(R.string.settings_updates_title),
                    style = MaterialTheme.typography.titleSmall,
                )
            }
            Spacer(Modifier.height(6.dp))
            SwitchRow(
                title = stringResource(R.string.settings_auto_updates),
                checked = state.autoCheckUpdates,
                onCheckedChange = onAutoCheckUpdatesChanged,
            )
            if (!state.canInstallPackages) {
                Spacer(Modifier.height(8.dp))
                HintBubble(
                    title = stringResource(R.string.settings_update_unknown_sources_title),
                    text = stringResource(R.string.settings_update_unknown_sources_hint),
                    icon = Icons.Filled.Security,
                    tailPosition = HintTailPosition.BottomStart,
                    actionLabel = stringResource(R.string.action_open_settings),
                    onAction = onOpenInstallPermissionSettings,
                    modifier = Modifier.testTag("unknown_sources_hint"),
                )
            }
            Spacer(Modifier.height(8.dp))
            val busy = state.updateStatus is UiUpdateStatus.Checking ||
                state.updateStatus is UiUpdateStatus.Downloading
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                InkOutlinedButton(
                    onClick = onCheckForUpdates,
                    enabled = !busy,
                    modifier = Modifier.testTag("check_updates_btn"),
                ) {
                    Text(stringResource(R.string.settings_check_now))
                }
                val ready = state.updateStatus as? UiUpdateStatus.Ready
                if (ready != null) {
                    HoneyButton(onClick = { onInstallUpdate(ready) }) {
                        Text(stringResource(R.string.settings_install_version, ready.version))
                    }
                    InkOutlinedButton(
                        onClick = { onSkipUpdateVersion(ready.version) },
                        modifier = Modifier.testTag("skip_update_btn"),
                    ) {
                        Text(stringResource(R.string.action_skip_version))
                    }
                }
            }

            when (val st = state.updateStatus) {
                UiUpdateStatus.Idle -> Unit
                UiUpdateStatus.Checking -> {
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = stringResource(R.string.settings_update_checking),
                        style = MaterialTheme.typography.bodySmall,
                        color = palette.textMuted,
                    )
                }

                is UiUpdateStatus.UpToDate -> {
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = stringResource(R.string.settings_update_up_to_date, st.current),
                        style = MaterialTheme.typography.bodySmall,
                        color = palette.online,
                    )
                }

                is UiUpdateStatus.Skipped -> {
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = stringResource(R.string.settings_update_skipped, st.version),
                        style = MaterialTheme.typography.bodySmall,
                        color = palette.textMuted,
                    )
                }

                is UiUpdateStatus.Downloading -> {
                    Spacer(Modifier.height(8.dp))
                    val doneFmt = Formatter.formatShortFileSize(context, st.downloaded)
                    val total = st.total
                    val label = if (total != null && total > 0L) {
                        val pct = ((st.downloaded * 100L) / total).coerceIn(0L, 100L).toInt()
                        val totalFmt = Formatter.formatShortFileSize(context, total)
                        stringResource(
                            R.string.settings_update_downloading_pct,
                            st.version,
                            pct,
                            doneFmt,
                            totalFmt,
                        )
                    } else {
                        stringResource(R.string.settings_update_downloading_indet, st.version, doneFmt)
                    }
                    Text(label, style = MaterialTheme.typography.bodySmall)
                    Spacer(Modifier.height(4.dp))
                    if (total != null && total > 0L) {
                        LinearProgressIndicator(
                            progress = { (st.downloaded.toFloat() / total.toFloat()).coerceIn(0f, 1f) },
                            color = palette.honey,
                            trackColor = palette.cloudAccent,
                            modifier = Modifier.fillMaxWidth(),
                        )
                    } else {
                        LinearProgressIndicator(
                            color = palette.honey,
                            trackColor = palette.cloudAccent,
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }

                is UiUpdateStatus.Ready -> {
                    Spacer(Modifier.height(8.dp))
                    Text(
                        text = stringResource(R.string.settings_update_ready, st.version),
                        style = MaterialTheme.typography.bodySmall,
                        color = palette.online,
                    )
                    if (st.notes.isNotBlank()) {
                        Spacer(Modifier.height(6.dp))
                        Surface(
                            shape = RoundedCornerShape(12.dp),
                            color = palette.cardWarm,
                            border = BorderStroke(1.2.dp, palette.border),
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Column(modifier = Modifier.padding(10.dp)) {
                                Text(
                                    text = stringResource(R.string.settings_update_notes_title, st.version),
                                    style = MaterialTheme.typography.labelLarge,
                                )
                                Spacer(Modifier.height(4.dp))
                                Text(
                                    text = st.notes,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = palette.textMuted,
                                )
                            }
                        }
                    }
                }

                is UiUpdateStatus.Error -> {
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = stringResource(R.string.settings_update_error, st.message),
                        style = MaterialTheme.typography.bodySmall,
                        color = palette.error,
                    )
                }
            }
        }

        // Device identity
        SkyInkCard(modifier = Modifier.fillMaxWidth()) {
            Text(
                text = stringResource(R.string.settings_identity_title),
                style = MaterialTheme.typography.titleSmall,
            )
            Spacer(Modifier.height(8.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                OutlinedTextField(
                    value = nameDraft,
                    onValueChange = { nameDraft = it },
                    label = { Text(stringResource(R.string.settings_device_name)) },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
                HoneyButton(onClick = { onDeviceNameChanged(nameDraft.trim()) }) {
                    Text(stringResource(R.string.action_save))
                }
            }
            Spacer(Modifier.height(6.dp))
            SwitchRow(
                title = stringResource(R.string.settings_hide_name),
                checked = state.hideName,
                onCheckedChange = onHideNameChanged,
            )
            SwitchRow(
                title = stringResource(R.string.settings_confirm_incoming),
                checked = state.confirmIncoming,
                onCheckedChange = onConfirmIncomingChanged,
            )
            SwitchRow(
                title = stringResource(R.string.settings_auto_clipboard),
                checked = state.autoSyncClipboardOnOpen,
                onCheckedChange = onAutoSyncClipboardChanged,
            )
        }

        // Group state
        SkyInkCard(modifier = Modifier.fillMaxWidth()) {
            Text(
                text = stringResource(R.string.settings_group_state, state.status.state),
                style = MaterialTheme.typography.titleSmall,
            )
            Spacer(Modifier.height(8.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                InkOutlinedButton(onClick = { onStateCommand("pause") }) {
                    Text(stringResource(R.string.settings_state_pause))
                }
                InkOutlinedButton(onClick = { onStateCommand("resume") }) {
                    Text(stringResource(R.string.settings_state_resume))
                }
                InkOutlinedButton(onClick = { onStateCommand("leave") }) {
                    Text(stringResource(R.string.settings_state_leave))
                }
                HoneyButton(onClick = { onStateCommand("rejoin") }) {
                    Text(stringResource(R.string.settings_state_rejoin))
                }
            }
        }

        // Network profiles
        SkyInkCard(
            modifier = Modifier
                .fillMaxWidth()
                .testTag("profiles_card"),
        ) {
            Text(
                text = stringResource(R.string.settings_profiles_title),
                style = MaterialTheme.typography.titleSmall,
            )
            Spacer(Modifier.height(8.dp))
            OutlinedTextField(
                value = profileName,
                onValueChange = { profileName = it },
                label = { Text(stringResource(R.string.settings_profile_label)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            Row(verticalAlignment = Alignment.CenterVertically) {
                Checkbox(
                    checked = profileAutoJoin,
                    onCheckedChange = { profileAutoJoin = it },
                )
                Text(stringResource(R.string.settings_profile_auto_join))
            }
            HoneyButton(
                onClick = {
                    if (profileName.isNotBlank()) {
                        onSaveProfile(profileName.trim(), profileAutoJoin)
                        profileName = ""
                    }
                },
                enabled = profileName.isNotBlank(),
            ) {
                Text(stringResource(R.string.settings_profile_save))
            }

            state.profiles.forEach { profile ->
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = 6.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    val cur = if (profile.current) {
                        " ${stringResource(R.string.settings_profile_current)}"
                    } else {
                        ""
                    }
                    Text(
                        text = "${profile.name}$cur • ${profile.networks} net(s)",
                        style = MaterialTheme.typography.bodySmall,
                    )
                    TextButton(onClick = { onForgetProfile(profile.name) }) {
                        Text(stringResource(R.string.action_forget), color = palette.error)
                    }
                }
            }
        }

        Text(
            text = stringResource(R.string.settings_version_footer, state.version),
            style = MaterialTheme.typography.bodySmall,
            color = palette.textMuted,
        )
    }
}

@Composable
private fun SwitchRow(
    title: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = title,
            style = MaterialTheme.typography.bodyMedium,
            modifier = Modifier.weight(1f),
        )
        Spacer(Modifier.width(8.dp))
        Switch(checked = checked, onCheckedChange = onCheckedChange)
    }
}
