package com.bakaswipe.app.data

import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.json.JSONArray
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class SkippedStoreTest {
    @get:Rule val tmp = TemporaryFolder()

    private fun anime(id: Int) = Anime(
        id = id, title = "A$id", titleEn = "En$id", picture = "p$id.jpg", year = 2000 + id, season = "fall",
        mean = 7.5, episodes = id, mediaType = "tv", genres = listOf("Drama"), synopsis = "long synopsis $id",
        studios = listOf("Studio"),
    )

    @Test fun ecritureAsynchroneEtRelecture() = runTest {
        val file = File(tmp.root, "skipped.json")
        val store = SkippedStore(file, backgroundScope)
        assertEquals(emptyList<Anime>(), store.load())

        store.save(listOf(anime(1)))
        store.save(listOf(anime(2), anime(1)))
        runCurrent()

        val raw = file.readText()
        assertFalse("le synopsis n'est pas stocké", raw.contains("synopsis"))
        val reread = SkippedStore(file, backgroundScope).load()
        assertEquals(listOf(anime(2), anime(1)).map { it.copy(synopsis = null) }, reread)
        assertFalse(File(tmp.root, "skipped.json.tmp").exists())
    }

    @Test fun cacheEnAvanceSurLeFichier() = runTest {
        val file = File(tmp.root, "skipped.json")
        val store = SkippedStore(file, backgroundScope)
        store.load()
        store.save(listOf(anime(3)))
        // Pas encore écrit, mais load() renvoie le dernier état
        assertEquals(listOf(anime(3)), store.load())
    }

    @Test fun migrationAncienFormat() = runTest {
        val file = File(tmp.root, "skipped.json")
        val legacy = JSONArray(listOf(anime(1), anime(2), anime(1)).map { it.toJson() }).toString()
        val loaded = SkippedStore(file, backgroundScope).load(legacy)
        assertEquals(listOf(1, 2), loaded.map { it.id })
        assertTrue(file.exists())
        // Le fichier prime ensuite sur l'ancien format
        assertEquals(listOf(1, 2), SkippedStore(file, backgroundScope).load("[]").map { it.id })
    }

    @Test fun fichierCorrompu_listeVide() = runTest {
        val file = File(tmp.root, "skipped.json").apply { writeText("{pas du json") }
        assertEquals(emptyList<Anime>(), SkippedStore(file, backgroundScope).load())
    }
}
