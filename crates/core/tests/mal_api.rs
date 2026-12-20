//! MAL client tests against a fake HTTP server (std only).

use bakaswipe_core::mal::{MalApi, MalError, TokenStore, query_param};
use bakaswipe_core::model::MalStatus;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone)]
struct Req {
    method: String,
    path: String,
    auth: Option<String>,
    body: String,
}

struct Resp {
    code: u16,
    body: String,
    headers: Vec<(String, String)>,
}

fn resp(code: u16, body: &str) -> Resp {
    Resp { code, body: body.into(), headers: vec![] }
}

type Handler = Arc<dyn Fn(&Req, usize) -> Resp + Send + Sync>;

/// Minimal HTTP/1.1 server: one response per connection (`Connection: close`).
struct FakeServer {
    base: String,
    requests: Arc<Mutex<Vec<Req>>>,
}

impl FakeServer {
    fn start(handler: Handler) -> FakeServer {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let requests: Arc<Mutex<Vec<Req>>> = Arc::default();
        let reqs = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let reqs = reqs.clone();
                let handler = handler.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let mut parts = line.split_whitespace();
                    let method = parts.next().unwrap_or_default().to_owned();
                    let path = parts.next().unwrap_or_default().to_owned();
                    let (mut len, mut auth) = (0usize, None);
                    loop {
                        let mut h = String::new();
                        reader.read_line(&mut h).unwrap();
                        let h = h.trim_end();
                        if h.is_empty() {
                            break;
                        }
                        let (k, v) = h.split_once(':').unwrap();
                        match k.to_ascii_lowercase().as_str() {
                            "content-length" => len = v.trim().parse().unwrap(),
                            "authorization" => auth = Some(v.trim().to_owned()),
                            _ => {}
                        }
                    }
                    let mut body = vec![0; len];
                    reader.read_exact(&mut body).unwrap();
                    let req = Req { method, path, auth, body: String::from_utf8(body).unwrap() };
                    let n = {
                        let mut r = reqs.lock().unwrap();
                        r.push(req.clone());
                        r.len() - 1
                    };
                    let rsp = handler(&req, n);
                    let mut out = format!(
                        "HTTP/1.1 {} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                        rsp.code,
                        rsp.body.len()
                    );
                    for (k, v) in &rsp.headers {
                        out += &format!("{k}: {v}\r\n");
                    }
                    out += "\r\n";
                    out += &rsp.body;
                    let _ = stream.write_all(out.as_bytes());
                });
            }
        });
        FakeServer { base, requests }
    }

    /// Scripted responses, in order.
    fn scripted(responses: Vec<Resp>) -> FakeServer {
        let q = Arc::new(Mutex::new(responses.into_iter()));
        FakeServer::start(Arc::new(move |_, _| {
            q.lock().unwrap().next().unwrap_or_else(|| resp(599, "no more responses"))
        }))
    }

    fn requests(&self) -> Vec<Req> {
        self.requests.lock().unwrap().clone()
    }
}

#[derive(Default)]
struct MemTokens(Mutex<(String, String)>);

impl MemTokens {
    fn new(a: &str, r: &str) -> Arc<MemTokens> {
        Arc::new(MemTokens(Mutex::new((a.into(), r.into()))))
    }
}

impl TokenStore for MemTokens {
    fn tokens(&self) -> (String, String) {
        self.0.lock().unwrap().clone()
    }
    fn save_tokens(&self, a: &str, r: &str) {
        *self.0.lock().unwrap() = (a.into(), r.into());
    }
}

const TOKEN_OK: &str = r#"{"access_token":"AT2","refresh_token":"RT2","expires_in":2678400}"#;

fn api(server: &FakeServer, tokens: Arc<MemTokens>) -> MalApi {
    api_with_oauth(server, tokens, &format!("{}/oauth", server.base))
}

fn api_with_oauth(server: &FakeServer, tokens: Arc<MemTokens>, oauth: &str) -> MalApi {
    let mut a = MalApi::new(tokens, Arc::new(|| "cid".to_string()));
    a.api_base = format!("{}/v2", server.base);
    a.oauth_base = oauth.to_owned();
    a.base_backoff = Duration::from_millis(1);
    a
}

#[test]
fn authenticated_request() {
    let s = FakeServer::scripted(vec![resp(200, r#"{"name":"yanis"}"#)]);
    assert_eq!(api(&s, MemTokens::new("AT1", "RT1")).me().unwrap(), "yanis");
    let r = &s.requests()[0];
    assert_eq!(r.auth.as_deref(), Some("Bearer AT1"));
    assert_eq!(r.path, "/v2/users/@me?");
}

#[test]
fn refresh_on_401_then_replay() {
    let s = FakeServer::scripted(vec![resp(401, ""), resp(200, TOKEN_OK), resp(200, r#"{"name":"yanis"}"#)]);
    let t = MemTokens::new("AT1", "RT1");
    assert_eq!(api(&s, t.clone()).me().unwrap(), "yanis");
    assert_eq!(t.tokens(), ("AT2".into(), "RT2".into()));
    let r = s.requests();
    assert_eq!(r[1].path, "/oauth/token");
    assert!(r[1].body.contains("grant_type=refresh_token"));
    assert!(r[1].body.contains("refresh_token=RT1"));
    assert_eq!(r[2].auth.as_deref(), Some("Bearer AT2"));
}

#[test]
fn refresh_refused_session_expired() {
    let s = FakeServer::scripted(vec![resp(401, ""), resp(400, r#"{"error":"invalid_grant"}"#)]);
    assert_eq!(api(&s, MemTokens::new("AT1", "RT1")).me(), Err(MalError::AuthExpired));
}

#[test]
fn no_token_session_expired_without_request() {
    let s = FakeServer::scripted(vec![]);
    assert_eq!(api(&s, MemTokens::new("", "")).me(), Err(MalError::AuthExpired));
    assert!(s.requests().is_empty());
}

#[test]
fn refresh_network_failure_no_logout() {
    // OAuth server unreachable: network error, not AuthExpired, and the tokens are kept.
    let dead = TcpListener::bind("127.0.0.1:0").unwrap();
    let dead_url = format!("http://{}/oauth", dead.local_addr().unwrap());
    drop(dead);
    let s = FakeServer::scripted(vec![resp(401, "")]);
    let t = MemTokens::new("AT1", "RT1");
    match api_with_oauth(&s, t.clone(), &dead_url).me() {
        Err(MalError::Network(_)) => {}
        other => panic!("{other:?}"),
    }
    assert_eq!(t.tokens().1, "RT1");
}

#[test]
fn refresh_5xx_no_logout() {
    let s = FakeServer::scripted(vec![resp(401, ""), resp(503, "")]);
    match api(&s, MemTokens::new("AT1", "RT1")).me() {
        Err(MalError::Http { code: 503, .. }) => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn still_401_after_refresh_session_expired() {
    let s = FakeServer::scripted(vec![resp(401, ""), resp(200, TOKEN_OK), resp(401, "")]);
    assert_eq!(api(&s, MemTokens::new("AT1", "RT1")).me(), Err(MalError::AuthExpired));
}

#[test]
fn concurrent_refresh_single_call() {
    let s = FakeServer::start(Arc::new(|r, _| {
        std::thread::sleep(Duration::from_millis(20));
        if r.path == "/oauth/token" {
            resp(200, TOKEN_OK)
        } else if r.auth.as_deref() == Some("Bearer AT2") {
            resp(200, r#"{"name":"ok"}"#)
        } else {
            resp(401, "")
        }
    }));
    let a = Arc::new(api(&s, MemTokens::new("AT1", "RT1")));
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let a = a.clone();
            std::thread::spawn(move || a.me())
        })
        .collect();
    for h in handles {
        assert_eq!(h.join().unwrap().unwrap(), "ok");
    }
    assert_eq!(s.requests().iter().filter(|r| r.path == "/oauth/token").count(), 1);
}

#[test]
fn retries_on_429_and_5xx() {
    let s = FakeServer::scripted(vec![
        Resp { code: 429, body: String::new(), headers: vec![("Retry-After".into(), "0".into())] },
        resp(502, ""),
        resp(200, r#"{"name":"yanis"}"#),
    ]);
    assert_eq!(api(&s, MemTokens::new("AT1", "RT1")).me().unwrap(), "yanis");
    assert_eq!(s.requests().len(), 3);
}

#[test]
fn gives_up_after_max_attempts() {
    let s = FakeServer::scripted(vec![resp(500, "boum"), resp(500, "boum"), resp(500, "boum")]);
    assert_eq!(api(&s, MemTokens::new("AT1", "RT1")).me(), Err(MalError::Http { code: 500, body: "boum".into() }));
    assert_eq!(s.requests().len(), 3);
}

#[test]
fn no_retry_on_client_error() {
    let s = FakeServer::scripted(vec![resp(400, "")]);
    assert!(matches!(api(&s, MemTokens::new("AT1", "RT1")).me(), Err(MalError::Http { code: 400, .. })));
    assert_eq!(s.requests().len(), 1);
}

#[test]
fn token_post_never_retried() {
    let s = FakeServer::scripted(vec![resp(503, ""), resp(200, TOKEN_OK)]);
    assert!(matches!(api(&s, MemTokens::new("", "")).exchange_code("c", "v"), Err(MalError::Http { code: 503, .. })));
    assert_eq!(s.requests().len(), 1);
}

#[test]
fn delete_missing_404_ignored() {
    let s = FakeServer::scripted(vec![resp(404, "")]);
    api(&s, MemTokens::new("AT1", "RT1")).delete_status(42).unwrap();
    let r = &s.requests()[0];
    assert_eq!((r.method.as_str(), r.path.as_str()), ("DELETE", "/v2/anime/42/my_list_status"));
}

#[test]
fn update_status_form() {
    let s = FakeServer::scripted(vec![resp(200, r#"{"status":"completed","score":8,"num_episodes_watched":12}"#)]);
    api(&s, MemTokens::new("AT1", "RT1")).update_status(42, MalStatus::Completed, Some(8), Some(12)).unwrap();
    let r = &s.requests()[0];
    assert_eq!(r.method, "PUT");
    assert_eq!(r.body, "status=completed&score=8&num_watched_episodes=12");
}

#[test]
fn update_status_not_applied() {
    // MAL ignoring the body stores a default entry: it must be reported, not silently accepted.
    let s = FakeServer::scripted(vec![resp(200, r#"{"status":"watching","score":0}"#)]);
    let e = api(&s, MemTokens::new("AT1", "RT1")).update_status(42, MalStatus::Completed, Some(8), None).unwrap_err();
    assert_eq!(e, MalError::NotApplied("stored: watching, score 0".into()));
    // Status only (no score sent): the stored score doesn't matter.
    let s = FakeServer::scripted(vec![resp(200, r#"{"status":"on_hold","score":7}"#)]);
    api(&s, MemTokens::new("AT1", "RT1")).update_status(42, MalStatus::OnHold, None, None).unwrap();
}

#[test]
fn my_list_follows_pagination() {
    // The "next" link points to the server itself: its address is only known after startup.
    let base: Arc<std::sync::OnceLock<String>> = Arc::default();
    let b = base.clone();
    let s = FakeServer::start(Arc::new(move |r, _| {
        if r.path.contains("offset=1") {
            resp(
                200,
                r#"{"data":[{"node":{"id":2,"title":"B"},"list_status":{"status":"plan_to_watch","score":0}}],"paging":{}}"#,
            )
        } else {
            let next = format!("{}/v2/users/@me/animelist?offset=1", b.get().unwrap());
            resp(
                200,
                &format!(
                    r#"{{"data":[{{"node":{{"id":1,"title":"A"}},"list_status":{{"status":"completed","score":9,"num_episodes_watched":12,"updated_at":"2026-01-01T00:00:00+00:00"}}}}],"paging":{{"next":"{next}"}}}}"#
                ),
            )
        }
    }));
    base.set(s.base.clone()).unwrap();
    let list = api(&s, MemTokens::new("AT1", "RT1")).my_list(true).unwrap();
    assert_eq!(list.iter().map(|e| e.anime.id).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(list[0].status, Some(MalStatus::Completed));
    assert_eq!((list[0].score, list[0].watched), (9, 12));
    assert_eq!(list[0].updated_at.as_deref(), Some("2026-01-01T00:00:00+00:00"));
    assert_eq!(list[1].status, Some(MalStatus::PlanToWatch));
    assert_eq!(list[1].updated_at, None);
    assert!(s.requests()[0].path.contains("fields=list_status%2Cid%2Ctitle"));
    assert_eq!(s.requests().len(), 2);
}

#[test]
fn code_exchange() {
    let s = FakeServer::scripted(vec![resp(200, TOKEN_OK)]);
    let t = MemTokens::new("", "");
    let a = api(&s, t.clone());
    let url = a.auth_url("VER~ifier", "st4te");
    assert_eq!(query_param(&url, "client_id").as_deref(), Some("cid"));
    a.exchange_code("thecode", "VER~ifier").unwrap();
    assert_eq!(t.tokens(), ("AT2".into(), "RT2".into()));
    let body = &s.requests()[0].body;
    assert!(body.contains("grant_type=authorization_code"));
    assert!(body.contains("code=thecode"));
    assert!(body.contains("code_verifier=VER~ifier") || body.contains("code_verifier=VER%7Eifier"));
}

#[test]
fn ranking_and_season() {
    let nodes =
        r#"{"data":[{"node":{"id":1,"title":"A","media_type":"movie"}},{"node":{"id":2,"title":"B"}}],"paging":{}}"#;
    let s = FakeServer::scripted(vec![resp(200, nodes), resp(200, nodes)]);
    let a = api(&s, MemTokens::new("AT1", "RT1"));
    assert_eq!(a.ranking("movie", 50, 100, false).unwrap().len(), 2);
    assert_eq!(a.season(1998, "spring", 25, true).unwrap()[0].type_key(), "movie");
    let r = s.requests();
    assert!(r[0].path.starts_with("/v2/anime/ranking?ranking_type=movie&limit=50&offset=100&fields="));
    assert!(r[0].path.ends_with("&nsfw=false"));
    assert!(r[1].path.starts_with("/v2/anime/season/1998/spring?sort=anime_num_list_users&limit=25"));
}
