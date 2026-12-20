package com.bakaswipe.app.data

import android.content.Context
import androidx.core.content.edit
import java.util.Calendar

class Prefs(ctx: Context) : TokenStore {
    private val sp = ctx.getSharedPreferences("bakaswipe", Context.MODE_PRIVATE)

    private fun str(key: String) = sp.getString(key, "") ?: ""
    private fun put(key: String, v: String) = sp.edit { putString(key, v) }

    var clientId: String
        get() = str("client_id")
        set(v) = put("client_id", v)
    override var accessToken: String
        get() = str("access_token")
        set(v) = put("access_token", v)
    override var refreshToken: String
        get() = str("refresh_token")
        set(v) = put("refresh_token", v)
    override var pkceVerifier: String
        get() = str("pkce_verifier")
        set(v) = put("pkce_verifier", v)
    override var pkceState: String
        get() = str("pkce_state")
        set(v) = put("pkce_state", v)

    fun loadFilters(): Filters {
        val d = Filters(yearMax = Calendar.getInstance().get(Calendar.YEAR))
        return Filters(
            mode = DeckMode.entries.firstOrNull { it.name == sp.getString("mode", null) } ?: d.mode,
            yearFilter = sp.getBoolean("year_filter", d.yearFilter),
            yearMin = sp.getInt("year_min", d.yearMin),
            yearMax = sp.getInt("year_max", d.yearMax),
            mediaTypes = sp.getStringSet("types", null)?.toSet() ?: d.mediaTypes,
            nsfw = sp.getBoolean("nsfw", d.nsfw),
            englishTitles = sp.getBoolean("english", d.englishTitles),
        )
    }

    fun saveFilters(f: Filters) = sp.edit {
        putString("mode", f.mode.name)
        putBoolean("year_filter", f.yearFilter)
        putInt("year_min", f.yearMin)
        putInt("year_max", f.yearMax)
        putStringSet("types", f.mediaTypes)
        putBoolean("nsfw", f.nsfw)
        putBoolean("english", f.englishTitles)
    }

    /** Ancien stockage des "Pas vu" (≤ v1.0.3), migré vers [SkippedStore]. */
    fun legacySkipped(): String? = sp.getString("skipped", null)

    fun dropLegacySkipped() = sp.edit { remove("skipped") }
}
