package com.usagepulse.android.data

import com.usagepulse.android.TestFixtures
import com.usagepulse.android.core.AndroidAppSettings
import com.usagepulse.android.core.ProviderType
import com.usagepulse.android.core.StatusBarHeaderMode
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SecureAccountStoreTest {

    @Test
    fun isolatesMultiAccountClaudeCredentialsAndRedactsSecretsInToString() {
        val (files, _, store) = TestFixtures.createStore()

        val claudePersonal = TestFixtures.sampleAccount(
            accountId = "c-personal",
            alias = "Personal",
            planLabel = "Claude Max (5x)"
        )
        val claudeWork = TestFixtures.sampleAccount(
            accountId = "c-work",
            alias = "Work",
            emailOrIdentifier = "work@company.com",
            planLabel = "Claude Pro",
            createdAt = "2026-12-07T03:05:00Z"
        )

        val personalCred = StoredCredential.ClaudeWebCredential("sk-ant-sid-personal-secret")
        val workCred = StoredCredential.ClaudeWebCredential("sk-ant-sid-work-secret")

        assertFalse(personalCred.toString().contains("sk-ant-sid"))
        assertTrue(personalCred.toString().contains("[REDACTED]"))

        store.upsertAccountWithCredential(claudePersonal, personalCred)
        store.upsertAccountWithCredential(claudeWork, workCred)

        // Ensure metadata JSON never contains raw secrets
        val rawAccountsJson = files.accounts.getString("accounts_v1").orEmpty()
        assertFalse(rawAccountsJson.contains("sk-ant-sid"))

        assertEquals(2, store.accountsFlow.value.size)
        assertEquals(personalCred, store.getCredential(ProviderType.CLAUDE, "c-personal"))
        assertEquals(workCred, store.getCredential(ProviderType.CLAUDE, "c-work"))

        // Polling floor >= 60s enforcement
        val savedSettings = store.updateSettings(AndroidAppSettings(pollingIntervalSeconds = 15L))
        assertEquals(60L, savedSettings.pollingIntervalSeconds)

        // Delete removes both metadata and encrypted vault entry
        assertTrue(store.deleteAccount("c-personal"))
        assertNull(store.getCredential(ProviderType.CLAUDE, "c-personal"))
        assertEquals(1, store.accountsFlow.value.size)
    }

    @Test
    fun formerDualSettingLoadsAsSinglePeak() {
        val store = TestFixtures.createStore { files ->
            files.settings.putString(
                "settings_v1",
                TestFixtures.legacySettingsJson(
                    statusBarMode = "dual_claude_gemini",
                    pollingIntervalSeconds = 120L
                )
            )
        }.store

        val loaded = store.settingsFlow.value
        assertEquals(StatusBarHeaderMode.SINGLE_PEAK, loaded.statusBarMode)
        assertEquals(120L, loaded.pollingIntervalSeconds)
        assertFalse(loaded.thresholdAlertsEnabled)
    }

    @Test
    fun legacySettingsWithoutShowPaceMarkerLoadAsTrueAndFalsePersists() {
        // v0.2.0 settings_v1 written before the showPaceMarker key existed.
        val (files, vaultKeys, store) = TestFixtures.createStore { files ->
            files.settings.putString(
                "settings_v1",
                TestFixtures.legacySettingsJson(
                    statusBarMode = "single_peak",
                    pollingIntervalSeconds = 240L
                )
            )
        }

        val loaded = store.settingsFlow.value
        assertTrue(loaded.showPaceMarker)
        // Existing values are preserved (no settings wipe).
        assertEquals(240L, loaded.pollingIntervalSeconds)
        assertFalse(loaded.thresholdAlertsEnabled)

        val saved = store.updateSettings(loaded.copy(showPaceMarker = false))
        assertFalse(saved.showPaceMarker)
        assertTrue(
            files.settings.getString("settings_v1").orEmpty().contains("\"showPaceMarker\":false")
        )

        val reloaded = SecureAccountStore(files, vaultKeys).settingsFlow.value
        assertFalse(reloaded.showPaceMarker)
        assertEquals(240L, reloaded.pollingIntervalSeconds)
    }

    @Test
    fun unreadableAccountIsLeftOutAndTheSavedTextIsKept() {
        val readable = Json.encodeToString(TestFixtures.sampleAccount(accountId = "c-1"))
        val saved = """[$readable,{"accountId":"c-2","provider":"from_a_newer_version"}]"""
        for ((raw, expected) in listOf(saved to listOf("c-1"), "[{" to emptyList(), "{}" to emptyList())) {
            val (files, _, store) = TestFixtures.createStore {
                it.accounts.putString("accounts_v1", raw)
                it.snapshots.putString("snapshots_v1", raw)
                it.settings.putString("settings_v1", "[")
            }
            assertEquals(raw, expected, store.accountsFlow.value.map { it.accountId })
            assertTrue(store.snapshotsFlow.value.isEmpty())
            assertEquals(AndroidAppSettings(), store.settingsFlow.value)

            store.upsertAccountMetadata(TestFixtures.sampleAccount(accountId = "c-3"))
            assertEquals(raw, files.accounts.getString("accounts_v1.unreadable"))
            assertEquals("[", files.settings.getString("settings_v1.unreadable"))
        }
    }

    @Test
    fun pollResultsLeaveTheOtherFilesAlone() {
        val (files, _, store) = TestFixtures.createStore()
        store.upsertAccountWithCredential(
            TestFixtures.sampleAccount(accountId = "c-1"),
            StoredCredential.ClaudeWebCredential("key")
        )
        val before = listOf(files.credentials, files.accounts, files.settings, files.alerts)
            .map { file -> file.keys().associateWith(file::getString) }
        assertTrue(store.saveSnapshotIfAccountExists(TestFixtures.sampleSnapshot(accountId = "c-1")))
        val after = listOf(files.credentials, files.accounts, files.settings, files.alerts)
            .map { file -> file.keys().associateWith(file::getString) }
        assertEquals(before, after)
        assertEquals(setOf("snapshots_v1"), files.snapshots.keys())
    }

    @Test
    fun updateAccountIfPresentAndSaveSnapshotIfExistsNeverResurrectDeletedAccount() {
        val store = TestFixtures.createStore().store
        val acct = TestFixtures.sampleAccount(accountId = "c-race", alias = "Before")
        store.upsertAccountMetadata(acct)

        val renamed = store.updateAccountIfPresent("c-race") { it.copy(alias = "After") }
        assertEquals("After", renamed?.alias)

        val snap = TestFixtures.sampleSnapshot(accountId = "c-race")
        assertTrue(store.saveSnapshotIfAccountExists(snap))
        assertTrue(store.snapshotsFlow.value.containsKey("c-race"))

        assertTrue(store.deleteAccount("c-race"))
        assertNull(store.updateAccountIfPresent("c-race") { it.copy(alias = "Ghost") })
        assertFalse(store.saveSnapshotIfAccountExists(snap))
        assertTrue(store.accountsFlow.value.isEmpty())
        assertTrue(store.snapshotsFlow.value.isEmpty())
    }

    @Test
    fun alertMarkersOfFinishedCyclesArePruned() {
        val now = java.time.Instant.parse("2026-12-14T12:00:00Z").toEpochMilli()
        val (files, _, store) = TestFixtures.createStore()
        val running = listOf(
            "c-1:seven_day:2026-12-14T15:00:00Z:70",
            "reset_done:c-1:seven_day:2026-12-14T15:00:00Z"
        )
        val finished = "c-1:five_hour:2026-12-10T10:00:00Z:85"
        val permanent = listOf("auth_expired:c-1", "c-1:extra_usage:static:70")
        (running + finished + permanent).forEach(store::markAlertFired)

        store.pruneAlertKeys(now)

        assertEquals((running + permanent).toSet(), files.alerts.keys())
    }
}
