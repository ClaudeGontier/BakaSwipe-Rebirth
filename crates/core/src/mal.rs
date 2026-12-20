//! MyAnimeList API v2 client (blocking, ureq + rustls).
//!
//! - 401 => a single refresh (serialized: MAL rotates the refresh token), then the request is replayed.
//! - Refresh rejected by MAL (4xx) => [`MalError::AuthExpired`]: the only cause of logout.
//!   A network error or a 5xx during the refresh does not log out.
//! - 429 / 5xx / network errors => retries with exponential backoff (Retry-After honored).
//!   Writes to my_list_status (PUT with absolute values, DELETE) are idempotent, hence
//!   retryable; POSTs to the token endpoint are not.

use crate::model::{Anime, ListEntry, MalStatus};
use serde_json::Value;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use ureq::Agent;
use ureq::http::Response;

pub const REDIRECT: &str = "bakaswipe://oauth";
const FIELDS: &str =
    "id,title,alternative_titles,main_picture,start_season,mean,genres,num_episodes,media_type,synopsis,studios";
const MAX_RETRY_AFTER: Duration = Duration::from_secs(30);
const MAX_BODY: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum MalError {
    /// Non-2xx HTTP response (after any retries).
    Http { code: u16, body: String },
    /// Session expired for good: the user must sign in again.
    AuthExpired,
    /// No network, timeout, TLS…
    Network(String),
    /// Unreadable response.
    Parse(String),
    /// Local error (invalid OAuth state…).
    Local(String),
    /// MAL answered 2xx but stored something else than what was sent.
    NotApplied(String),
}

impl fmt::Display for MalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MalError::Http { code, body } => write!(f, "MAL HTTP {code}: {body}"),
            MalError::AuthExpired => f.write_str("Session expired, please sign in again"),
            MalError::Network(e) => write!(f, "Can't reach MAL ({e}), try again"),
            MalError::Parse(e) => write!(f, "Unreadable MAL response: {e}"),
            MalError::Local(e) => f.write_str(e),
            MalError::NotApplied(e) => write!(f, "MAL didn't apply the change ({e})"),
        }
    }
}

impl std::error::Error for MalError {}

/// `BAKASWIPE_DEBUG=1`: logs every MAL request and its outcome to stderr (tokens are never printed).
pub fn debug(msg: impl FnOnce() -> String) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("BAKASWIPE_DEBUG").is_some_and(|v| !v.is_empty() && v != "0")) {
        eprintln!("bakaswipe[debug] {}", msg());
    }
}

fn debug_result(what: &str, r: &Result<String>) {
    debug(|| match r {
        Ok(txt) => format!("{what} -> OK {}", txt.chars().take(300).collect::<String>()),
        Err(e) => format!("{what} -> ERROR {e:?}"),
    });
}

pub type Result<T> = std::result::Result<T, MalError>;

/// Where the client reads/writes tokens (config file in production, memory in tests).
pub trait TokenStore: Send + Sync {
    /// (access token, refresh token), empty strings if missing.
    fn tokens(&self) -> (String, String);
    fn save_tokens(&self, access: &str, refresh: &str);
}

/// Percent-encoding (RFC 3986, unreserved characters kept).
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// URL parameters (to read the OAuth redirect `bakaswipe://oauth?code=…&state=…`).
pub fn query_param(url: &str, key: &str) -> Option<String> {
    let query = url.split_once('?')?.1.split('#').next().unwrap_or_default();
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        (url_decode(k) == key).then(|| url_decode(v))
    })
}

fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// MAL authorization URL (PKCE `plain`, the only mode MAL supports: challenge = verifier).
pub fn auth_url(oauth_base: &str, client_id: &str, verifier: &str, state: &str) -> String {
    format!(
        "{oauth_base}/authorize?response_type=code&client_id={}&code_challenge={}&code_challenge_method=plain&state={}&redirect_uri={}",
        url_encode(client_id),
        url_encode(verifier),
        url_encode(state),
        url_encode(REDIRECT),
    )
}

type Resp = Response<ureq::Body>;

pub struct MalApi {
    agent: Agent,
    tokens: Arc<dyn TokenStore>,
    client_id: Arc<dyn Fn() -> String + Send + Sync>,
    pub api_base: String,
    pub oauth_base: String,
    pub max_attempts: u32,
    pub base_backoff: Duration,
    refresh_lock: Mutex<()>,
}

impl MalApi {
    pub fn new(tokens: Arc<dyn TokenStore>, client_id: Arc<dyn Fn() -> String + Send + Sync>) -> MalApi {
        let agent: Agent = Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_global(Some(Duration::from_secs(60)))
            .http_status_as_error(false)
            .user_agent(concat!("BakaSwipe/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        MalApi {
            agent,
            tokens,
            client_id,
            api_base: "https://api.myanimelist.net/v2".into(),
            oauth_base: "https://myanimelist.net/v1/oauth2".into(),
            max_attempts: 3,
            base_backoff: Duration::from_secs(1),
            refresh_lock: Mutex::new(()),
        }
    }

    pub fn auth_url(&self, verifier: &str, state: &str) -> String {
        auth_url(&self.oauth_base, &(self.client_id)(), verifier, state)
    }

    // ---------------- OAuth ----------------

    pub fn exchange_code(&self, code: &str, verifier: &str) -> Result<()> {
        let cid = (self.client_id)();
        self.token_request(&[
            ("client_id", cid.as_str()),
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", verifier),
        ])
    }

    fn token_request(&self, form: &[(&str, &str)]) -> Result<()> {
        let url = format!("{}/token", self.oauth_base);
        let r = self.execute(false, &|| self.agent.post(&url).send_form(form.iter().copied()));
        let grant = form.iter().find(|(k, _)| *k == "grant_type").map_or("", |(_, v)| *v);
        debug(|| format!("POST {url} grant_type={grant} -> {}", if r.is_ok() { "OK" } else { "ERROR" }));
        let txt = r?;
        let j: Value = serde_json::from_str(&txt).map_err(|e| MalError::Parse(e.to_string()))?;
        let access = j
            .get("access_token")
            .and_then(Value::as_str)
            .ok_or_else(|| MalError::Parse("missing access_token".into()))?;
        let refresh = match j.get("refresh_token").and_then(Value::as_str) {
            Some(r) => r.to_owned(),
            None => self.tokens.tokens().1,
        };
        self.tokens.save_tokens(access, &refresh);
        Ok(())
    }

    /// Serialized; if the token changed while waiting, another thread already renewed it.
    fn refresh(&self, expired: &str) -> Result<()> {
        let _guard = self.refresh_lock.lock().unwrap_or_else(|p| p.into_inner());
        let (access, refresh) = self.tokens.tokens();
        if access != expired {
            return Ok(());
        }
        if refresh.is_empty() {
            return Err(MalError::AuthExpired);
        }
        let cid = (self.client_id)();
        match self.token_request(&[
            ("client_id", cid.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh.as_str()),
        ]) {
            // 400/401 = invalid or expired refresh token. 429/5xx = MAL is down: no reason to log out.
            Err(MalError::Http { code, .. }) if (400..500).contains(&code) && code != 429 => Err(MalError::AuthExpired),
            other => other,
        }
    }

    // ---------------- Transport ----------------

    fn execute(&self, retryable: bool, send: &dyn Fn() -> std::result::Result<Resp, ureq::Error>) -> Result<String> {
        let mut attempt = 0;
        loop {
            attempt += 1;
            let last = !retryable || attempt >= self.max_attempts;
            let wait = match send() {
                Ok(mut r) => {
                    let code = r.status().as_u16();
                    let body = r.body_mut().with_config().limit(MAX_BODY).read_to_string();
                    match body {
                        Ok(txt) if (200..300).contains(&code) => return Ok(txt),
                        Ok(txt) => {
                            let transient = code == 429 || code >= 500;
                            if !transient || last {
                                return Err(MalError::Http { code, body: txt.chars().take(200).collect() });
                            }
                            retry_after(&r).unwrap_or_else(|| self.backoff(attempt))
                        }
                        Err(e) if last => return Err(MalError::Network(e.to_string())),
                        Err(_) => self.backoff(attempt),
                    }
                }
                Err(e) if last => return Err(MalError::Network(e.to_string())),
                Err(_) => self.backoff(attempt),
            };
            std::thread::sleep(wait);
        }
    }

    fn backoff(&self, attempt: u32) -> Duration {
        self.base_backoff * (1 << (attempt - 1).min(8))
    }

    /// Authenticated request, with automatic refresh on 401.
    fn call(&self, send: &dyn Fn(&str) -> std::result::Result<Resp, ureq::Error>) -> Result<String> {
        let token = self.tokens.tokens().0;
        if token.is_empty() {
            return Err(MalError::AuthExpired);
        }
        let bearer = format!("Bearer {token}");
        match self.execute(true, &|| send(&bearer)) {
            Err(MalError::Http { code: 401, .. }) => {}
            other => return other,
        }
        self.refresh(&token)?;
        let bearer = format!("Bearer {}", self.tokens.tokens().0);
        match self.execute(true, &|| send(&bearer)) {
            // Still 401 with a brand-new token: the session is no longer valid.
            Err(MalError::Http { code: 401, .. }) => Err(MalError::AuthExpired),
            other => other,
        }
    }

    fn get_json(&self, url: &str) -> Result<Value> {
        let r = self.call(&|auth| self.agent.get(url).header("Authorization", auth).call());
        debug(|| match &r {
            Ok(txt) => format!("GET {url} -> OK ({} bytes)", txt.len()),
            Err(e) => format!("GET {url} -> ERROR {e:?}"),
        });
        let txt = r?;
        serde_json::from_str(&txt).map_err(|e| MalError::Parse(e.to_string()))
    }

    fn url(&self, path: &str, query: &[(&str, &str)]) -> String {
        let q: Vec<String> = query.iter().map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v))).collect();
        format!("{}{path}?{}", self.api_base, q.join("&"))
    }

    // ---------------- Endpoints ----------------

    pub fn me(&self) -> Result<String> {
        let j = self.get_json(&self.url("/users/@me", &[]))?;
        Ok(j.get("name").and_then(Value::as_str).unwrap_or_default().to_owned())
    }

    /// `kind`: all, bypopularity, tv, ova, movie, special…
    pub fn ranking(&self, kind: &str, limit: u32, offset: u32, nsfw: bool) -> Result<Vec<Anime>> {
        let (limit, offset) = (limit.to_string(), offset.to_string());
        let url = self.url(
            "/anime/ranking",
            &[
                ("ranking_type", kind),
                ("limit", &limit),
                ("offset", &offset),
                ("fields", FIELDS),
                ("nsfw", bool_str(nsfw)),
            ],
        );
        Ok(parse_nodes(&self.get_json(&url)?))
    }

    /// Season sorted by member count => the first results are the most popular.
    pub fn season(&self, year: i32, season: &str, limit: u32, nsfw: bool) -> Result<Vec<Anime>> {
        let limit = limit.to_string();
        let url = self.url(
            &format!("/anime/season/{year}/{season}"),
            &[("sort", "anime_num_list_users"), ("limit", &limit), ("fields", FIELDS), ("nsfw", bool_str(nsfw))],
        );
        Ok(parse_nodes(&self.get_json(&url)?))
    }

    /// The user's full list (pagination followed automatically).
    pub fn my_list(&self, full: bool) -> Result<Vec<ListEntry>> {
        let fields = if full { format!("list_status,{FIELDS}") } else { "list_status".to_owned() };
        let mut next =
            Some(self.url("/users/@me/animelist", &[("fields", &fields), ("limit", "1000"), ("nsfw", "true")]));
        let mut out = Vec::new();
        while let Some(url) = next.take() {
            let j = self.get_json(&url)?;
            let Some(data) = j.get("data").and_then(Value::as_array) else { break };
            for o in data {
                let Some(anime) = o.get("node").and_then(Anime::from_node) else { continue };
                let ls = o.get("list_status");
                let field = |k: &str| ls.and_then(|l| l.get(k));
                out.push(ListEntry {
                    anime,
                    status: field("status").and_then(Value::as_str).and_then(MalStatus::from_api),
                    score: field("score").and_then(Value::as_u64).unwrap_or(0).min(10) as u8,
                    watched: field("num_episodes_watched").and_then(Value::as_u64).unwrap_or(0) as u32,
                    updated_at: field("updated_at")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned),
                });
            }
            next = j
                .get("paging")
                .and_then(|p| p.get("next"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
        }
        Ok(out)
    }

    pub fn update_status(&self, id: u32, status: MalStatus, score: Option<u8>, watched: Option<u32>) -> Result<()> {
        let url = format!("{}/anime/{id}/my_list_status", self.api_base);
        let (score_txt, watched_txt) = (score.map(|s| s.to_string()), watched.map(|w| w.to_string()));
        let mut form = vec![("status", status.api())];
        if let Some(s) = &score_txt {
            form.push(("score", s));
        }
        if let Some(w) = &watched_txt {
            form.push(("num_watched_episodes", w));
        }
        // PUT + form body, as in MAL's own documentation.
        let r = self.call(&|auth| self.agent.put(&url).header("Authorization", auth).send_form(form.iter().copied()));
        let body: Vec<String> = form.iter().map(|(k, v)| format!("{k}={v}")).collect();
        debug_result(&format!("PUT {url} {}", body.join("&")), &r);
        let txt = r?;
        // MAL answers with the stored list status: check that the update was really applied.
        let v: Value = serde_json::from_str(&txt).map_err(|e| MalError::Parse(e.to_string()))?;
        let got_status = v.get("status").and_then(Value::as_str).unwrap_or_default();
        let got_score = v.get("score").and_then(Value::as_u64).unwrap_or(0);
        if got_status != status.api() || score.is_some_and(|s| u64::from(s) != got_score) {
            return Err(MalError::NotApplied(format!("stored: {got_status}, score {got_score}")));
        }
        Ok(())
    }

    /// "Not watched" = no status on MAL => entry deletion. 404 = already gone, OK.
    pub fn delete_status(&self, id: u32) -> Result<()> {
        let url = format!("{}/anime/{id}/my_list_status", self.api_base);
        let r = self.call(&|auth| self.agent.delete(&url).header("Authorization", auth).call());
        debug_result(&format!("DELETE {url}"), &r);
        match r {
            Ok(_) | Err(MalError::Http { code: 404, .. }) => Ok(()),
            Err(e) => Err(e),
        }
    }
}

fn bool_str(b: bool) -> &'static str {
    if b { "true" } else { "false" }
}

fn retry_after(r: &Resp) -> Option<Duration> {
    let secs: u64 = r.headers().get("retry-after")?.to_str().ok()?.trim().parse().ok()?;
    Some(Duration::from_secs(secs).min(MAX_RETRY_AFTER))
}

fn parse_nodes(j: &Value) -> Vec<Anime> {
    j.get("data")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|o| o.get("node").and_then(Anime::from_node)).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_encoding() {
        assert_eq!(url_encode("bakaswipe://oauth"), "bakaswipe%3A%2F%2Foauth");
        assert_eq!(url_encode("aZ09-._~"), "aZ09-._~");
        assert_eq!(url_encode("é"), "%C3%A9");
    }

    #[test]
    fn parses_oauth_redirect() {
        let u = "bakaswipe://oauth?code=abc%2Fdef&state=xy~z#frag";
        assert_eq!(query_param(u, "code").as_deref(), Some("abc/def"));
        assert_eq!(query_param(u, "state").as_deref(), Some("xy~z"));
        assert_eq!(query_param(u, "error"), None);
        assert_eq!(
            query_param("bakaswipe://oauth?error=access_denied&error_description=No+thanks", "error_description")
                .as_deref(),
            Some("No thanks")
        );
        assert_eq!(query_param("bakaswipe://oauth", "code"), None);
        assert_eq!(query_param("x://y?a=%", "a").as_deref(), Some("%"));
    }

    #[test]
    fn authorization_url() {
        let u = auth_url("https://mal/oauth2", "cid", "ver~1", "st");
        assert!(u.starts_with("https://mal/oauth2/authorize?response_type=code&client_id=cid"));
        assert_eq!(query_param(&u, "code_challenge").as_deref(), Some("ver~1"));
        assert_eq!(query_param(&u, "code_challenge_method").as_deref(), Some("plain"));
        assert_eq!(query_param(&u, "redirect_uri").as_deref(), Some(REDIRECT));
    }
}
