package com.bakaswipe.app.ui

import android.app.Application
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.bakaswipe.app.BuildConfig
import com.bakaswipe.app.data.Anime
import com.bakaswipe.app.data.AuthExpiredException
import com.bakaswipe.app.data.Deck
import com.bakaswipe.app.data.DeckQuery
import com.bakaswipe.app.data.Filters
import com.bakaswipe.app.data.ListEntry
import com.bakaswipe.app.data.MalApi
import com.bakaswipe.app.data.MalException
import com.bakaswipe.app.data.MalStatus
import com.bakaswipe.app.data.Prefs
import com.bakaswipe.app.data.SkippedStore
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.io.IOException
import kotlin.random.Random

class AppViewModel(app: Application) : AndroidViewModel(app) {
    val prefs = Prefs(app)
    private val api = MalApi(prefs, clientId = { prefs.clientId.ifBlank { BuildConfig.MAL_CLIENT_ID } })
    private val skippedStore = SkippedStore.get(app)

    var loggedIn by mutableStateOf(prefs.accessToken.isNotBlank()); private set
    var userName by mutableStateOf<String?>(null); private set
    var authError by mutableStateOf<String?>(null); private set
    var filters by mutableStateOf(prefs.loadFilters()); private set
    var toast by mutableStateOf<String?>(null)

    // --- Deck de swipe ---
    val deck = mutableStateListOf<Anime>()
    var deckLoading by mutableStateOf(false); private set
    var deckError by mutableStateOf<String?>(null); private set
    var lastAction by mutableStateOf<Pair<Anime, MalStatus?>?>(null); private set

    // --- Listes ---
    var library by mutableStateOf<List<ListEntry>?>(null); private set
    var libraryLoading by mutableStateOf(false); private set
    var skipped by mutableStateOf<List<Anime>>(emptyList()); private set
    private var skippedIds: Set<Int> = emptySet()
    private val skippedLoaded = CompletableDeferred<Unit>()

    private val listedIds = mutableSetOf<Int>()
    private val seenIds = mutableSetOf<Int>()
    /** Fin de classement connue par type de classement (offset max utile). */
    private val rankingCaps = mutableMapOf<String, Int>()
    private var fillJob: Job? = null
    private val writeLock = Mutex()

    init {
        viewModelScope.launch {
            val legacy = prefs.legacySkipped()
            val loaded = withContext(Dispatchers.IO) { skippedStore.load(legacy) }
            if (legacy != null) prefs.dropLegacySkipped()
            setSkipped(loaded, persist = false)
            skippedLoaded.complete(Unit)
        }
        if (loggedIn) bootstrap()
    }

    // ================= Erreurs =================

    /**
     * Message lisible pour l'erreur, ou null si elle a été traitée (session expirée => déconnexion).
     * Les erreurs réseau ne déconnectent jamais.
     */
    private fun describe(e: Exception): String? = when (e) {
        is AuthExpiredException -> {
            logout()
            authError = e.message
            null
        }
        is MalException -> e.message
        is IOException -> "Pas de connexion à MAL (${e.javaClass.simpleName}), réessaie"
        else -> e.message ?: "Erreur inattendue"
    }

    // ================= Auth =================

    fun startLogin(clientId: String): String? {
        if (clientId.isBlank()) {
            authError = "Renseigne ton Client ID MAL"
            return null
        }
        authError = null
        prefs.clientId = clientId.trim()
        return api.buildAuthUrl()
    }

    fun handleRedirect(uri: Uri) {
        val code = uri.getQueryParameter("code")
        if (code == null) {
            authError = uri.getQueryParameter("error_description") ?: uri.getQueryParameter("error") ?: "Connexion annulée"
            return
        }
        val state = uri.getQueryParameter("state")
        viewModelScope.launch {
            try {
                api.exchangeCode(code, state)
                authError = null
                loggedIn = true
                bootstrap()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                authError = if (e is IOException) "Pas de connexion à MAL, réessaie" else e.message
            }
        }
    }

    fun logout() {
        prefs.accessToken = ""
        prefs.refreshToken = ""
        fillJob?.cancel()
        deckLoading = false
        deck.clear(); listedIds.clear(); seenIds.clear()
        library = null; userName = null; lastAction = null
        loggedIn = false
    }

    private fun bootstrap() {
        viewModelScope.launch {
            deckError = null
            try {
                userName = api.me()
                val ids = api.myList(full = false).map { it.anime.id }
                listedIds.clear(); listedIds += ids
                refill()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                deckError = describe(e)
            }
        }
    }

    /** Bouton "Réessayer" : refait le bootstrap si on n'a jamais réussi à charger la liste. */
    fun retry() {
        if (userName == null) bootstrap() else refill(force = true)
    }

    // ================= Deck =================

    fun refill(force: Boolean = false) {
        if (!loggedIn || fillJob?.isActive == true) return
        if (!force && deck.size >= 6) return
        fillJob = viewModelScope.launch {
            deckLoading = true
            deckError = null
            try {
                skippedLoaded.await()
                var attempts = 0
                while (deck.size < 12 && attempts < 10) {
                    attempts++
                    val f = filters
                    val batch = fetchBatch(f)
                    val fresh = Deck.fresh(batch, f) { id ->
                        id in listedIds || id in seenIds || id in skippedIds || deck.any { it.id == id }
                    }.shuffled().take(5)
                    fresh.forEach { seenIds += it.id }
                    deck.addAll(fresh)
                }
                if (deck.isEmpty()) deckError = "Aucun anime trouvé avec ces filtres, élargis-les un peu 🤷"
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                deckError = describe(e)
            } finally {
                deckLoading = false
            }
        }
    }

    /** Tirage semi-aléatoire selon le mode, les formats et le filtre d'années (cf. [Deck.plan]). */
    private suspend fun fetchBatch(f: Filters): List<Anime> = when (val q = Deck.plan(f, Random, rankingCaps)) {
        is DeckQuery.Season -> api.season(q.year, q.season, q.limit, f.nsfw)
        is DeckQuery.Ranking -> api.ranking(q.type, q.limit, q.offset, f.nsfw).also { page ->
            Deck.capAfter(q, page.size)?.let { cap ->
                rankingCaps[q.type] = minOf(rankingCaps[q.type] ?: Int.MAX_VALUE, cap)
            }
        }
    }

    fun updateFilters(f: Filters) {
        // Les caps dépendent du NSFW (moins d'entrées sans)
        if (f.nsfw != filters.nsfw) rankingCaps.clear()
        filters = f
        prefs.saveFilters(f)
        fillJob?.cancel()
        seenIds.removeAll(deck.map { it.id }.toSet())
        deck.clear()
        deckLoading = false
        refill(force = true)
    }

    // ================= Actions de swipe =================

    fun markCompleted(a: Anime, score: Int) =
        swipeWrite(a, MalStatus.COMPLETED) { api.updateStatus(a.id, MalStatus.COMPLETED, score, a.episodes.takeIf { it > 0 }) }

    fun markStatus(a: Anime, s: MalStatus) = swipeWrite(a, s) { api.updateStatus(a.id, s, null, null) }

    fun markSkipped(a: Anime) {
        deck.remove(a)
        addSkipped(a)
        lastAction = a to null
        refill()
    }

    private fun swipeWrite(a: Anime, s: MalStatus, block: suspend () -> Unit) {
        deck.remove(a)
        listedIds += a.id
        lastAction = a to s
        refill()
        viewModelScope.launch {
            try {
                writeLock.withLock { block() }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                listedIds -= a.id
                if (lastAction?.first?.id == a.id) lastAction = null
                // Déjà remis dans le deck si le swipe a été annulé entre-temps
                if (deck.none { it.id == a.id }) deck.add(0, a)
                describe(e)?.let { toast = "Échec MAL : $it" }
            }
        }
    }

    fun undo() {
        val (a, s) = lastAction ?: return
        lastAction = null
        if (s == null) {
            removeSkipped(a.id)
        } else {
            listedIds -= a.id
            viewModelScope.launch {
                try {
                    writeLock.withLock { api.deleteStatus(a.id) }
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    describe(e)?.let { toast = "Annulation échouée : $it" }
                }
            }
        }
        if (deck.none { it.id == a.id }) deck.add(0, a)
    }

    // ================= Listes =================

    fun loadLibrary() {
        if (!loggedIn || libraryLoading) return
        viewModelScope.launch {
            libraryLoading = true
            try {
                val lib = api.myList(full = true)
                library = lib
                listedIds.clear(); listedIds += lib.map { it.anime.id }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                describe(e)?.let { toast = "Impossible de charger ta liste : $it" }
            } finally {
                libraryLoading = false
            }
        }
    }

    /**
     * Modifie une entrée depuis les listes.
     * status == null => retirer (de MAL, ou de "Pas vu" si l'entrée est locale).
     */
    fun editEntry(e: ListEntry, status: MalStatus?, score: Int) {
        val a = e.anime
        val wasSkipped = e.status == null
        if (wasSkipped && status == null) {
            removeSkipped(a.id)
            return
        }
        viewModelScope.launch {
            try {
                writeLock.withLock {
                    if (status == null) api.deleteStatus(a.id)
                    else api.updateStatus(
                        a.id, status, score,
                        if (status == MalStatus.COMPLETED && a.episodes > 0) a.episodes else null,
                    )
                }
                if (status == null) {
                    // Retiré de MAL => passe en "Pas vu" pour ne pas revenir dans le deck
                    listedIds -= a.id
                    addSkipped(a)
                } else {
                    listedIds += a.id
                    // Retiré des "Pas vu" seulement une fois l'écriture MAL réussie
                    if (wasSkipped) removeSkipped(a.id)
                }
                loadLibrary()
            } catch (ex: CancellationException) {
                throw ex
            } catch (ex: Exception) {
                describe(ex)?.let { toast = "Échec : $it" }
            }
        }
    }

    // ================= "Pas vu" (local) =================

    private fun setSkipped(list: List<Anime>, persist: Boolean = true) {
        skipped = list
        skippedIds = list.mapTo(HashSet(list.size)) { it.id }
        if (persist) skippedStore.save(list)
    }

    private fun addSkipped(a: Anime) = setSkipped(listOf(a) + skipped.filterNot { it.id == a.id })

    private fun removeSkipped(id: Int) {
        if (id in skippedIds) setSkipped(skipped.filterNot { it.id == id })
    }

    fun clearSkipped() = setSkipped(emptyList())
}
