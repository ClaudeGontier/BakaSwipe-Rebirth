package com.bakaswipe.app.data

import android.content.Context
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import org.json.JSONArray
import java.io.File

/**
 * Liste locale "Pas vu" (MAL ne stocke pas ce statut), plus récent en premier.
 *
 * Stockée dans un fichier JSON dédié, sans synopsis (inutile ici, et c'est l'essentiel du poids).
 * Les écritures se font hors du thread principal, regroupées (seule la dernière version compte),
 * et atomiques (fichier temporaire + rename) : un swipe = une affectation, plus de sérialisation
 * de toute la liste sur le thread UI.
 *
 * [scope] doit survivre au ViewModel (sinon une écriture en cours serait perdue) et tourner sur IO :
 * en prod, une seule instance par processus via [get].
 */
class SkippedStore(private val file: File, scope: CoroutineScope) {

    companion object {
        @Volatile private var instance: SkippedStore? = null

        fun get(ctx: Context): SkippedStore = instance ?: synchronized(this) {
            instance ?: SkippedStore(
                File(ctx.applicationContext.filesDir, "skipped.json"),
                CoroutineScope(SupervisorJob() + Dispatchers.IO),
            ).also { instance = it }
        }
    }

    private val pending = MutableStateFlow<List<Anime>?>(null)

    /** Dernier état connu (peut être en avance sur le fichier si une écriture est en attente). */
    @Volatile private var cache: List<Anime>? = null

    init {
        // StateFlow est conflaté : si plusieurs swipes arrivent pendant une écriture, seul le dernier état est écrit.
        scope.launch { pending.filterNotNull().collect { write(it) } }
    }

    /** Bloquant. Migre l'ancien format SharedPreferences si [legacy] est fourni. */
    @Synchronized
    fun load(legacy: String? = null): List<Anime> {
        cache?.let { return it }
        val list = when {
            file.exists() -> parse(file.readText())
            legacy != null -> parse(legacy).also { write(it) }
            else -> emptyList()
        }
        cache = list
        return list
    }

    fun save(list: List<Anime>) {
        cache = list
        pending.value = list
    }

    private fun parse(txt: String): List<Anime> = try {
        val a = JSONArray(txt)
        (0 until a.length()).map { Anime.fromNode(a.getJSONObject(it)) }.distinctBy { it.id }
    } catch (e: Exception) {
        emptyList()
    }

    @Synchronized
    private fun write(list: List<Anime>) {
        val tmp = File(file.parentFile, "${file.name}.tmp")
        tmp.writeText(JSONArray(list.map { it.toJson(withSynopsis = false) }).toString())
        if (!tmp.renameTo(file)) {
            file.delete()
            tmp.renameTo(file)
        }
    }
}
