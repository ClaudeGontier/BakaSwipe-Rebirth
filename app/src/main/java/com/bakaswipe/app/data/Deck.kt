package com.bakaswipe.app.data

import kotlin.random.Random

/** Requête à envoyer à MAL pour remplir le deck. */
sealed interface DeckQuery {
    data class Ranking(val type: String, val offset: Int, val limit: Int = Deck.PAGE) : DeckQuery
    data class Season(val year: Int, val season: String, val limit: Int) : DeckQuery
}

/** Logique pure du tirage semi-aléatoire (testable sans Android ni réseau). */
object Deck {
    const val PAGE = 50
    val SEASONS = listOf("winter", "spring", "summer", "fall")

    /** Formats qui ont leur propre classement MAL (`ona` et `music` n'en ont pas). */
    val RANKED_TYPES = setOf("tv", "ova", "movie", "special")

    fun depth(mode: DeckMode) = when (mode) {
        DeckMode.POPULAR -> 500
        DeckMode.MIX -> 3000
        DeckMode.RANDOM -> 14000
    }

    fun seasonLimit(mode: DeckMode) = when (mode) {
        DeckMode.POPULAR -> 25
        DeckMode.MIX -> 80
        DeckMode.RANDOM -> 400
    }

    /**
     * Choisit la prochaine requête.
     * - Filtre d'années : saison aléatoire dans l'intervalle, triée par popularité.
     * - Sinon, si seuls certains formats "classés" sont cochés (ex. films uniquement) : classement
     *   de ce format, pour ne pas jeter 90 % du classement global côté client.
     * - Sinon : classement par popularité.
     *
     * [caps] = fin de classement connue par type (offset au-delà duquel MAL ne renvoie plus rien).
     */
    fun plan(f: Filters, rnd: Random, caps: Map<String, Int> = emptyMap()): DeckQuery {
        if (f.yearFilter) {
            val lo = minOf(f.yearMin, f.yearMax)
            val hi = maxOf(f.yearMin, f.yearMax)
            return DeckQuery.Season(rnd.nextInt(lo, hi + 1), SEASONS.random(rnd), seasonLimit(f.mode))
        }
        val types = f.mediaTypes
        val type = if (types.isNotEmpty() && types.all { it in RANKED_TYPES } && types.size < RANKED_TYPES.size) {
            types.sorted().random(rnd)
        } else "bypopularity"
        val depth = minOf(depth(f.mode), caps[type] ?: Int.MAX_VALUE).coerceAtLeast(PAGE)
        return DeckQuery.Ranking(type, rnd.nextInt(0, depth / PAGE) * PAGE)
    }

    /**
     * Fin de classement détectée : une page incomplète à [offset] signifie qu'il n'y a rien au-delà.
     * Renvoie la nouvelle borne, ou null si la page était pleine.
     */
    fun capAfter(q: DeckQuery.Ranking, received: Int): Int? =
        if (received < q.limit) q.offset + received else null

    /** Animes du lot qui peuvent entrer dans le deck. */
    fun fresh(batch: List<Anime>, f: Filters, excluded: (Int) -> Boolean): List<Anime> =
        batch.distinctBy { it.id }.filter { a ->
            !excluded(a.id) &&
                a.typeKey() in f.mediaTypes &&
                (!f.yearFilter || (a.year != null && a.year in minOf(f.yearMin, f.yearMax)..maxOf(f.yearMin, f.yearMax)))
        }
}
