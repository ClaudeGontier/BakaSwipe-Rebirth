package com.bakaswipe.app.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.random.Random

class DeckTest {

    private fun anime(id: Int, type: String = "tv", year: Int? = 2010) = Anime(
        id = id, title = "A$id", titleEn = null, picture = null, year = year, season = null, mean = null,
        episodes = 12, mediaType = type, genres = emptyList(), synopsis = null, studios = emptyList(),
    )

    @Test fun plan_sansFiltre_classementPopularite() {
        val f = Filters(mode = DeckMode.POPULAR)
        repeat(200) {
            val q = Deck.plan(f, Random(it)) as DeckQuery.Ranking
            assertEquals("bypopularity", q.type)
            assertTrue(q.offset in 0 until 500)
            assertEquals(0, q.offset % Deck.PAGE)
        }
    }

    @Test fun plan_profondeurSelonMode() {
        val offsets = (0 until 500).map {
            (Deck.plan(Filters(mode = DeckMode.RANDOM), Random(it)) as DeckQuery.Ranking).offset
        }
        assertTrue(offsets.max() > 3000)
        assertTrue(offsets.all { it < 14000 })
    }

    @Test fun plan_filmsSeuls_classementFilms() {
        val f = Filters(mediaTypes = setOf("movie"))
        assertEquals("movie", (Deck.plan(f, Random(1)) as DeckQuery.Ranking).type)
    }

    @Test fun plan_plusieursFormatsClasses_tireUnDesFormats() {
        val f = Filters(mediaTypes = setOf("movie", "ova"))
        val types = (0 until 100).map { (Deck.plan(f, Random(it)) as DeckQuery.Ranking).type }.toSet()
        assertEquals(setOf("movie", "ova"), types)
    }

    @Test fun plan_formatSansClassement_popularite() {
        for (types in listOf(setOf("ona"), setOf("movie", "ona"), setOf("tv", "ova", "movie", "special"))) {
            assertEquals("bypopularity", (Deck.plan(Filters(mediaTypes = types), Random(0)) as DeckQuery.Ranking).type)
        }
    }

    @Test fun plan_respecteFinDeClassement() {
        val f = Filters(mode = DeckMode.RANDOM, mediaTypes = setOf("special"))
        repeat(200) {
            val q = Deck.plan(f, Random(it), mapOf("special" to 1234)) as DeckQuery.Ranking
            assertTrue(q.offset < 1234)
        }
        // Cap minuscule : toujours au moins la première page
        assertEquals(0, (Deck.plan(f, Random(0), mapOf("special" to 0)) as DeckQuery.Ranking).offset)
    }

    @Test fun capAfter() {
        val q = DeckQuery.Ranking("movie", offset = 4000)
        assertNull(Deck.capAfter(q, Deck.PAGE))
        assertEquals(4020, Deck.capAfter(q, 20))
        assertEquals(4000, Deck.capAfter(q, 0))
    }

    @Test fun plan_filtreAnnees_saisonDansIntervalle() {
        val f = Filters(yearFilter = true, yearMin = 1995, yearMax = 1998, mode = DeckMode.MIX)
        repeat(200) {
            val q = Deck.plan(f, Random(it)) as DeckQuery.Season
            assertTrue(q.year in 1995..1998)
            assertTrue(q.season in Deck.SEASONS)
            assertEquals(80, q.limit)
        }
    }

    @Test fun fresh_filtre() {
        val f = Filters(yearFilter = true, yearMin = 2000, yearMax = 2010, mediaTypes = setOf("tv", "movie"))
        val batch = listOf(
            anime(1), // OK
            anime(1), // doublon
            anime(2, type = "ova"), // format exclu
            anime(3, year = 1999), // trop vieux
            anime(4, year = null), // année inconnue
            anime(5, type = "movie", year = 2000), // OK
            anime(6), // exclu (déjà vu / listé)
        )
        assertEquals(listOf(1, 5), Deck.fresh(batch, f) { it == 6 }.map { it.id })
    }

    @Test fun fresh_sansFiltreAnnees_accepteAnneeInconnue() {
        assertEquals(listOf(4), Deck.fresh(listOf(anime(4, year = null)), Filters()) { false }.map { it.id })
    }
}
