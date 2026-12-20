package com.bakaswipe.app.data

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

class AnimeTest {

    private val node = JSONObject(
        """
        {"id":5114,"title":"Hagane no Renkinjutsushi: Fullmetal Alchemist",
         "alternative_titles":{"en":"Fullmetal Alchemist: Brotherhood","ja":"鋼の錬金術師"},
         "main_picture":{"medium":"https://cdn/m.jpg","large":"https://cdn/l.jpg"},
         "start_season":{"year":2009,"season":"spring"},"mean":9.1,
         "genres":[{"id":1,"name":"Action"},{"id":2,"name":"Adventure"}],
         "num_episodes":64,"media_type":"tv","synopsis":"Deux frères…",
         "studios":[{"id":4,"name":"Bones"}]}
        """
    )

    @Test fun fromNode_litTousLesChamps() {
        val a = Anime.fromNode(node)
        assertEquals(5114, a.id)
        assertEquals("Fullmetal Alchemist: Brotherhood", a.displayTitle(en = true))
        assertEquals("Hagane no Renkinjutsushi: Fullmetal Alchemist", a.displayTitle(en = false))
        assertEquals("https://cdn/l.jpg", a.picture)
        assertEquals(2009, a.year)
        assertEquals("spring", a.season)
        assertEquals(9.1, a.mean!!, 0.0)
        assertEquals(64, a.episodes)
        assertEquals(listOf("Action", "Adventure"), a.genres)
        assertEquals(listOf("Bones"), a.studios)
        assertEquals("Deux frères…", a.synopsis)
    }

    @Test fun fromNode_champsAbsents() {
        val a = Anime.fromNode(JSONObject("""{"id":1,"title":"X","main_picture":{"medium":"m.jpg"}}"""))
        assertEquals("m.jpg", a.picture)
        assertNull(a.year)
        assertNull(a.mean)
        assertNull(a.titleEn)
        assertNull(a.synopsis)
        assertEquals(0, a.episodes)
        assertEquals("X", a.displayTitle(en = true))
    }

    @Test fun toJson_allerRetour() {
        val a = Anime.fromNode(node)
        assertEquals(a, Anime.fromNode(a.toJson()))
    }

    @Test fun toJson_sansSynopsis() {
        val j = Anime.fromNode(node).toJson(withSynopsis = false)
        assertFalse(j.has("synopsis"))
        assertEquals(Anime.fromNode(node).copy(synopsis = null), Anime.fromNode(j))
    }

    @Test fun typeKey_normalise() {
        fun key(t: String?) = Anime.fromNode(JSONObject().put("id", 1).put("media_type", t ?: "")).typeKey()
        assertEquals("tv", key("tv"))
        assertEquals("tv", key(null))
        assertEquals("tv", key("unknown"))
        assertEquals("special", key("tv_special"))
        assertEquals("music", key("cm"))
        assertEquals("music", key("pv"))
        assertEquals("movie", key("movie"))
        assertEquals("ona", key("ona"))
    }
}
