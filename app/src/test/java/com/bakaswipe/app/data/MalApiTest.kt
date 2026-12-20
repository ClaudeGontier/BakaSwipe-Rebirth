package com.bakaswipe.app.data

import kotlinx.coroutines.async
import kotlinx.coroutines.test.runTest
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Before
import org.junit.Test
import java.io.IOException
import java.util.concurrent.TimeUnit

class MalApiTest {

    private class MemTokens(
        override var accessToken: String = "AT1",
        override var refreshToken: String = "RT1",
        override var pkceVerifier: String = "",
        override var pkceState: String = "",
    ) : TokenStore

    private lateinit var server: MockWebServer
    private val tokens = MemTokens()
    private val http = OkHttpClient.Builder().readTimeout(5, TimeUnit.SECONDS).build()

    private fun api(oauthBase: String = server.url("/oauth").toString().trimEnd('/')) = MalApi(
        tokens, clientId = { "cid" }, http = http,
        apiBase = server.url("/v2").toString().trimEnd('/'), oauthBase = oauthBase,
        baseBackoffMs = 1,
    )

    private fun json(code: Int = 200, body: String = "{}", vararg headers: Pair<String, String>) =
        MockResponse.Builder().code(code).body(body).apply { headers.forEach { (k, v) -> addHeader(k, v) } }.build()

    private val tokenOk = """{"access_token":"AT2","refresh_token":"RT2","expires_in":2678400}"""

    @Before fun setUp() {
        server = MockWebServer()
        server.start()
    }

    @After fun tearDown() = server.close()

    @Test fun requeteAuthentifiee() = runTest {
        server.enqueue(json(body = """{"name":"yanis"}"""))
        assertEquals("yanis", api().me())
        val r = server.takeRequest()
        assertEquals("Bearer AT1", r.headers["Authorization"])
        assertEquals("/v2/users/@me", r.url.encodedPath)
    }

    @Test fun refreshSur401_puisRejoue() = runTest {
        server.enqueue(json(401))
        server.enqueue(json(body = tokenOk))
        server.enqueue(json(body = """{"name":"yanis"}"""))
        assertEquals("yanis", api().me())
        assertEquals("AT2", tokens.accessToken)
        assertEquals("RT2", tokens.refreshToken)
        server.takeRequest()
        val refresh = server.takeRequest()
        assertEquals("/oauth/token", refresh.url.encodedPath)
        assertTrue(refresh.body!!.utf8().contains("grant_type=refresh_token"))
        assertTrue(refresh.body!!.utf8().contains("refresh_token=RT1"))
        assertEquals("Bearer AT2", server.takeRequest().headers["Authorization"])
    }

    @Test fun refreshRefuse_sessionExpiree() = runTest {
        server.enqueue(json(401))
        server.enqueue(json(400, """{"error":"invalid_grant"}"""))
        try {
            api().me(); fail()
        } catch (e: AuthExpiredException) {
            // attendu
        }
    }

    @Test fun refreshImpossibleReseau_pasDeDeconnexion() = runTest {
        // Serveur OAuth injoignable : on doit avoir une IOException, pas AuthExpiredException
        val dead = MockWebServer().apply { start() }
        val deadUrl = dead.url("/oauth").toString().trimEnd('/')
        dead.close()
        server.enqueue(json(401))
        try {
            api(oauthBase = deadUrl).me(); fail()
        } catch (e: IOException) {
            assertEquals("RT1", tokens.refreshToken)
        }
    }

    @Test fun refresh5xx_pasDeDeconnexion() = runTest {
        server.enqueue(json(401))
        server.enqueue(json(503))
        try {
            api().me(); fail()
        } catch (e: MalException) {
            assertTrue(e !is AuthExpiredException)
            assertEquals(503, e.code)
        }
    }

    @Test fun refreshConcurrent_unSeulAppel() = runTest {
        // Deux requêtes en 401 en parallèle : un seul refresh, MAL faisant tourner le refresh token.
        server.dispatcher = object : mockwebserver3.Dispatcher() {
            override fun dispatch(request: mockwebserver3.RecordedRequest): MockResponse = when {
                request.url.encodedPath == "/oauth/token" -> json(body = tokenOk)
                request.headers["Authorization"] == "Bearer AT2" -> json(body = """{"name":"ok"}""")
                else -> json(401)
            }
        }
        val a = api()
        val r1 = async { a.me() }
        val r2 = async { a.me() }
        assertEquals("ok", r1.await())
        assertEquals("ok", r2.await())
        val paths = (0 until server.requestCount).map { server.takeRequest().url.encodedPath }
        assertEquals(1, paths.count { it == "/oauth/token" })
    }

    @Test fun reessaiSur429Et5xx() = runTest {
        server.enqueue(json(429, "", "Retry-After" to "0"))
        server.enqueue(json(502))
        server.enqueue(json(body = """{"name":"yanis"}"""))
        assertEquals("yanis", api().me())
        assertEquals(3, server.requestCount)
    }

    @Test fun abandonApresMaxTentatives() = runTest {
        repeat(3) { server.enqueue(json(500)) }
        try {
            api().me(); fail()
        } catch (e: MalException) {
            assertEquals(500, e.code)
        }
        assertEquals(3, server.requestCount)
    }

    @Test fun pasDeReessaiSurErreurClient() = runTest {
        server.enqueue(json(400))
        try {
            api().me(); fail()
        } catch (e: MalException) {
            assertEquals(400, e.code)
        }
        assertEquals(1, server.requestCount)
    }

    @Test fun deleteAbsent_404Ignore() = runTest {
        server.enqueue(json(404))
        api().deleteStatus(42)
        val r = server.takeRequest()
        assertEquals("DELETE", r.method)
        assertEquals("/v2/anime/42/my_list_status", r.url.encodedPath)
    }

    @Test fun updateStatus_formulaire() = runTest {
        server.enqueue(json())
        api().updateStatus(42, MalStatus.COMPLETED, 8, 12)
        val r = server.takeRequest()
        assertEquals("PATCH", r.method)
        assertEquals("status=completed&score=8&num_watched_episodes=12", r.body!!.utf8())
    }

    @Test fun maListe_suitLaPagination() = runTest {
        val next = server.url("/v2/users/@me/animelist?offset=1").toString()
        server.enqueue(json(body = """{"data":[{"node":{"id":1,"title":"A"},"list_status":{"status":"completed","score":9,"num_episodes_watched":12,"updated_at":"2026-01-01T00:00:00+00:00"}}],"paging":{"next":"$next"}}"""))
        server.enqueue(json(body = """{"data":[{"node":{"id":2,"title":"B"},"list_status":{"status":"plan_to_watch","score":0}}],"paging":{}}"""))
        val list = api().myList()
        assertEquals(listOf(1, 2), list.map { it.anime.id })
        assertEquals(MalStatus.COMPLETED, list[0].status)
        assertEquals(9, list[0].score)
        assertEquals(MalStatus.PLAN, list[1].status)
        assertEquals(null, list[1].updatedAt)
    }

    @Test fun exchangeCode_stateInvalide() = runTest {
        tokens.pkceState = "abc"
        try {
            api().exchangeCode("code", "xyz"); fail()
        } catch (e: MalException) {
            assertEquals(0, server.requestCount)
        }
    }

    @Test fun exchangeCode_ok_videLePkce() = runTest {
        val a = api()
        val url = okhttp3.HttpUrl.Builder().scheme("https").host("x").build().resolve(a.buildAuthUrl())!!
        assertEquals("plain", url.queryParameter("code_challenge_method"))
        val state = url.queryParameter("state")
        server.enqueue(json(body = tokenOk))
        a.exchangeCode("code", state)
        assertEquals("AT2", tokens.accessToken)
        assertEquals("", tokens.pkceVerifier)
        val form = java.net.URLDecoder.decode(server.takeRequest().body!!.utf8(), Charsets.UTF_8)
        assertTrue(form.contains("code_verifier=${url.queryParameter("code_challenge")}"))
    }
}
