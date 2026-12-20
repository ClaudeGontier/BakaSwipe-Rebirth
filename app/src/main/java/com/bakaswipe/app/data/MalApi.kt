package com.bakaswipe.app.data

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import okhttp3.FormBody
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.coroutines.executeAsync
import org.json.JSONObject
import java.io.IOException
import java.security.SecureRandom
import java.util.concurrent.TimeUnit

/** Erreur HTTP renvoyée par MAL (code 0 = erreur locale). */
open class MalException(val code: Int, msg: String) : Exception(msg)

/** Session vraiment expirée (refresh token refusé / absent) : il faut se reconnecter. */
class AuthExpiredException(msg: String = "Session expirée, reconnecte-toi") : MalException(401, msg)

/** Où MalApi lit/écrit les tokens (Prefs en prod, en mémoire dans les tests). */
interface TokenStore {
    var accessToken: String
    var refreshToken: String
    var pkceVerifier: String
    var pkceState: String
}

/**
 * Client MyAnimeList API v2. Fonctions suspendues, annulables et main-safe (réseau + parsing sur Dispatchers.IO).
 *
 * - 401 => un seul refresh (sérialisé), puis on rejoue la requête.
 * - Refresh refusé par MAL => [AuthExpiredException]. Erreur réseau pendant le refresh => IOException
 *   (on ne déconnecte pas l'utilisateur pour une coupure réseau).
 * - 429 / 5xx / erreurs réseau => réessais avec backoff exponentiel (Retry-After respecté).
 */
class MalApi(
    private val tokens: TokenStore,
    private val clientId: () -> String,
    private val http: OkHttpClient = defaultClient(),
    private val apiBase: String = "https://api.myanimelist.net/v2",
    private val oauthBase: String = "https://myanimelist.net/v1/oauth2",
    private val maxAttempts: Int = 3,
    private val baseBackoffMs: Long = 1_000,
) {

    companion object {
        const val REDIRECT = "bakaswipe://oauth"
        private const val FIELDS =
            "id,title,alternative_titles,main_picture,start_season,mean,genres,num_episodes,media_type,synopsis,studios"
        private const val CHARS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~"
        private const val MAX_RETRY_AFTER_MS = 30_000L

        fun defaultClient(): OkHttpClient = OkHttpClient.Builder()
            .connectTimeout(15, TimeUnit.SECONDS)
            .readTimeout(30, TimeUnit.SECONDS)
            .build()
    }

    private val rng = SecureRandom()
    private val refreshLock = Mutex()

    private suspend fun <T> io(block: suspend () -> T): T = withContext(Dispatchers.IO) { block() }

    private fun randomString(n: Int) = buildString { repeat(n) { append(CHARS[rng.nextInt(CHARS.length)]) } }

    // ---------------- OAuth2 (PKCE "plain", seul mode supporté par MAL) ----------------

    fun buildAuthUrl(): String {
        val verifier = randomString(96)
        val state = randomString(16)
        tokens.pkceVerifier = verifier
        tokens.pkceState = state
        return "$oauthBase/authorize".toHttpUrl().newBuilder()
            .addQueryParameter("response_type", "code")
            .addQueryParameter("client_id", clientId())
            .addQueryParameter("code_challenge", verifier)
            .addQueryParameter("code_challenge_method", "plain")
            .addQueryParameter("state", state)
            .addQueryParameter("redirect_uri", REDIRECT)
            .build().toString()
    }

    suspend fun exchangeCode(code: String, state: String?) = io {
        if (state.isNullOrEmpty() || state != tokens.pkceState) {
            throw MalException(0, "State OAuth invalide, recommence la connexion")
        }
        tokenRequest(
            FormBody.Builder()
                .add("client_id", clientId())
                .add("grant_type", "authorization_code")
                .add("code", code)
                .add("redirect_uri", REDIRECT)
                .add("code_verifier", tokens.pkceVerifier)
                .build()
        )
        // Usage unique
        tokens.pkceVerifier = ""
        tokens.pkceState = ""
    }

    /**
     * Sérialisé : MAL fait tourner le refresh token, deux refresh concurrents feraient échouer le second.
     * Si le token a déjà changé pendant l'attente, un autre appel l'a renouvelé.
     */
    private suspend fun refresh(expired: String) = refreshLock.withLock {
        if (tokens.accessToken != expired) return@withLock
        val rt = tokens.refreshToken
        if (rt.isBlank()) throw AuthExpiredException()
        try {
            tokenRequest(
                FormBody.Builder()
                    .add("client_id", clientId())
                    .add("grant_type", "refresh_token")
                    .add("refresh_token", rt)
                    .build()
            )
        } catch (e: MalException) {
            // 400/401 = refresh token invalide/expiré. 5xx/429 = MAL en carafe : pas une raison de déconnecter.
            if (e.code in 400..499 && e.code != 429) throw AuthExpiredException() else throw e
        }
    }

    private suspend fun tokenRequest(body: FormBody) {
        val req = Request.Builder().url("$oauthBase/token").post(body).build()
        val txt = execute(req, retryPost = false)
        val j = JSONObject(txt)
        tokens.accessToken = j.getString("access_token")
        tokens.refreshToken = j.optString("refresh_token", tokens.refreshToken)
    }

    // ---------------- Transport ----------------

    /**
     * Exécute la requête avec réessais. Les écritures sur my_list_status (PATCH avec valeurs absolues,
     * DELETE) sont idempotentes donc réessayables ; les POST (token) ne le sont pas.
     */
    private suspend fun execute(req: Request, retryPost: Boolean = true): String {
        val retryable = req.method != "POST" || retryPost
        var attempt = 0
        while (true) {
            attempt++
            val last = !retryable || attempt >= maxAttempts
            var waitMs: Long
            try {
                http.newCall(req).executeAsync().use { r ->
                    val txt = r.body.string()
                    if (r.isSuccessful) return txt
                    val transient = r.code == 429 || r.code >= 500
                    if (!transient || last) throw MalException(r.code, "MAL HTTP ${r.code} : ${txt.take(200)}")
                    waitMs = retryAfterMs(r) ?: backoff(attempt)
                }
            } catch (e: IOException) {
                if (last) throw e
                waitMs = backoff(attempt)
            }
            delay(waitMs)
        }
    }

    private fun backoff(attempt: Int) = baseBackoffMs shl (attempt - 1)

    private fun retryAfterMs(r: Response): Long? =
        r.header("Retry-After")?.trim()?.toLongOrNull()?.times(1000)?.coerceIn(0, MAX_RETRY_AFTER_MS)

    /** Requête authentifiée, avec refresh auto sur 401. */
    private suspend fun call(build: (Request.Builder) -> Request.Builder): String {
        val token = tokens.accessToken
        if (token.isBlank()) throw AuthExpiredException()
        try {
            return execute(build(Request.Builder()).header("Authorization", "Bearer $token").build())
        } catch (e: MalException) {
            if (e.code != 401 || e is AuthExpiredException) throw e
        }
        refresh(token)
        try {
            return execute(build(Request.Builder()).header("Authorization", "Bearer ${tokens.accessToken}").build())
        } catch (e: MalException) {
            // Toujours 401 avec un token tout neuf : la session n'est plus valide.
            if (e.code == 401) throw AuthExpiredException() else throw e
        }
    }

    private suspend fun getJson(url: HttpUrl): JSONObject = JSONObject(call { it.url(url).get() })

    private fun url(path: String, vararg q: Pair<String, String>): HttpUrl {
        val b = "$apiBase$path".toHttpUrl().newBuilder()
        q.forEach { (k, v) -> b.addQueryParameter(k, v) }
        return b.build()
    }

    private fun parseNodes(j: JSONObject): List<Anime> {
        val arr = j.optJSONArray("data") ?: return emptyList()
        return (0 until arr.length()).map { Anime.fromNode(arr.getJSONObject(it).getJSONObject("node")) }
    }

    // ---------------- Endpoints ----------------

    suspend fun me(): String = io { getJson(url("/users/@me")).optString("name") }

    /** [type] : all, bypopularity, tv, ova, movie, special… (cf. doc MAL /anime/ranking). */
    suspend fun ranking(type: String, limit: Int, offset: Int, nsfw: Boolean): List<Anime> = io {
        val u = url(
            "/anime/ranking",
            "ranking_type" to type, "limit" to "$limit", "offset" to "$offset",
            "fields" to FIELDS, "nsfw" to "$nsfw",
        )
        parseNodes(getJson(u))
    }

    /** Saison triée par nombre de membres => les premiers résultats sont les plus populaires. */
    suspend fun season(year: Int, season: String, limit: Int, nsfw: Boolean): List<Anime> = io {
        val u = url(
            "/anime/season/$year/$season",
            "sort" to "anime_num_list_users", "limit" to "$limit",
            "fields" to FIELDS, "nsfw" to "$nsfw",
        )
        parseNodes(getJson(u))
    }

    /** Liste complète de l'utilisateur (pagination suivie automatiquement). */
    suspend fun myList(full: Boolean = true): List<ListEntry> = io {
        val out = mutableListOf<ListEntry>()
        val fields = if (full) "list_status,$FIELDS" else "list_status"
        var next: HttpUrl? = url("/users/@me/animelist", "fields" to fields, "limit" to "1000", "nsfw" to "true")
        while (next != null) {
            val j = getJson(next)
            val arr = j.optJSONArray("data") ?: break
            for (i in 0 until arr.length()) {
                val o = arr.getJSONObject(i)
                val ls = o.optJSONObject("list_status")
                out += ListEntry(
                    anime = Anime.fromNode(o.getJSONObject("node")),
                    status = MalStatus.from(ls?.optString("status")),
                    score = ls?.optInt("score") ?: 0,
                    watched = ls?.optInt("num_episodes_watched") ?: 0,
                    updatedAt = ls?.optString("updated_at")?.takeIf { it.isNotBlank() },
                )
            }
            next = j.optJSONObject("paging")?.optString("next")?.takeIf { it.isNotBlank() }?.toHttpUrlOrNull()
        }
        out
    }

    suspend fun updateStatus(id: Int, status: MalStatus, score: Int?, watched: Int?): Unit = io {
        val b = FormBody.Builder().add("status", status.api)
        if (score != null) b.add("score", "$score")
        if (watched != null) b.add("num_watched_episodes", "$watched")
        val body = b.build()
        call { it.url("$apiBase/anime/$id/my_list_status").patch(body) }
    }

    /** "Pas vu" = aucun statut sur MAL => suppression de l'entrée. 404 = déjà absent, OK. */
    suspend fun deleteStatus(id: Int): Unit = io {
        try {
            call { it.url("$apiBase/anime/$id/my_list_status").delete() }
        } catch (e: MalException) {
            if (e.code != 404) throw e
        }
    }
}
