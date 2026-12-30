package com.usagepulse.android.data

import android.content.Context
import android.content.SharedPreferences

interface KeyValueBackend {
    fun getString(key: String): String?
    fun putString(key: String, value: String)
    fun remove(key: String)
    fun keys(): Set<String>
    fun removeAll(keys: Collection<String>)
}

class SharedPrefsBackend(private val prefs: SharedPreferences) : KeyValueBackend {
    override fun getString(key: String): String? = prefs.getString(key, null)

    override fun putString(key: String, value: String) {
        prefs.edit().putString(key, value).apply()
    }

    override fun remove(key: String) {
        prefs.edit().remove(key).apply()
    }

    override fun keys(): Set<String> = prefs.all.keys.toSet()

    override fun removeAll(keys: Collection<String>) {
        val editor = prefs.edit()
        keys.forEach(editor::remove)
        editor.apply()
    }
}

/**
 * The files of [SecureAccountStore]. Android writes a whole file again for every change, so the
 * snapshots, which change with every poll, are kept apart from the rest.
 */
class StoreFiles(
    val credentials: KeyValueBackend,
    val accounts: KeyValueBackend,
    val snapshots: KeyValueBackend,
    val settings: KeyValueBackend,
    val alerts: KeyValueBackend
) {
    companion object {
        fun open(context: Context): StoreFiles {
            fun file(name: String) = SharedPrefsBackend(
                context.getSharedPreferences("usagepulse_$name", Context.MODE_PRIVATE)
            )
            return StoreFiles(
                credentials = file("credentials"),
                accounts = file("accounts"),
                snapshots = file("snapshots"),
                settings = file("settings"),
                alerts = file("alerts")
            )
        }
    }
}
