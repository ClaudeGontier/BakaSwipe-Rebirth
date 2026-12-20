//! Controller: app state lives on the UI thread, network calls run on threads, results come back via
//! `slint::invoke_from_event_loop`. MAL writes go through a single thread (ordering guaranteed).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use bakaswipe_core::config::{Config, ConfigStore};
use bakaswipe_core::deck::{self, DeckQuery};
use bakaswipe_core::legacy;
use bakaswipe_core::mal::{self, MalApi, MalError};
use bakaswipe_core::model::{Anime, Filters, ListEntry, MalStatus, current_year};
use bakaswipe_core::rng::{self, Rng};
use bakaswipe_core::skipped::SkippedStore;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::images::{Images, Pixels, Size};
use crate::view::{self, SKIPPED_TAB};
use crate::{AppState, AppWindow, BUILTIN_CLIENT_ID, CardData, EntryData, Platform, TabData};

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

fn with_app(f: impl FnOnce(&Rc<App>)) {
    let app = APP.with(|a| a.borrow().clone());
    if let Some(a) = app {
        f(&a);
    }
}

/// Runs `f` on the UI thread (from any thread).
fn post(f: impl FnOnce(&Rc<App>) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || with_app(f));
}

/// `work` on a thread, then `done` on the UI thread.
fn bg<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(&Rc<App>, T) + Send + 'static) {
    std::thread::spawn(move || {
        let r = work();
        post(move |a| done(a, r));
    });
}

type Job = Box<dyn FnOnce() + Send>;

const DECK_TARGET: usize = 12;
const DECK_LOW: usize = 6;
const FILL_ATTEMPTS: u32 = 10;
const PER_BATCH: usize = 5;

struct State {
    filters: Filters,
    rng: Rng,
    deck: Vec<Anime>,
    /// Bumped on every filter change / logout: in-flight batches are ignored.
    fill_gen: u64,
    filling: bool,
    fill_attempts: u32,
    /// Known end of ranking per type (see deck::plan).
    caps: HashMap<String, u32>,
    listed: HashSet<u32>,
    seen: HashSet<u32>,
    skipped: Vec<Anime>,
    skipped_ids: HashSet<u32>,
    /// Last swipe (None = "Not watched"), for undo.
    last: Option<(Anime, Option<MalStatus>)>,
    user_name: Option<String>,
    library: Option<Vec<ListEntry>>,
    library_loading: bool,
    /// Card under the score / status dialog.
    pending: Option<Anime>,
    editing: Option<ListEntry>,
    top_id: Option<u32>,
    next_id: Option<u32>,
}

pub struct App {
    ui: slint::Weak<AppWindow>,
    platform: Box<dyn Platform>,
    cfg: Arc<ConfigStore>,
    api: Arc<MalApi>,
    skipped_store: SkippedStore,
    images: Images,
    writer: mpsc::Sender<Job>,
    /// Bumped on logout: earlier responses are ignored.
    session: Cell<u64>,
    st: RefCell<State>,
    top_model: RefCell<Rc<VecModel<CardData>>>,
    next_model: RefCell<Rc<VecModel<CardData>>>,
    entries: Rc<VecModel<EntryData>>,
    redirect_timer: slint::Timer,
}

pub fn run(platform: Box<dyn Platform>) -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    let _ = slint::set_xdg_app_id("bakaswipe");
    let app = App::new(&ui, platform);
    APP.with(|a| *a.borrow_mut() = Some(app.clone()));
    wire(&ui);
    app.start();
    let r = ui.run();
    app.skipped_store.flush();
    APP.with(|a| a.borrow_mut().take());
    r
}

impl App {
    fn new(ui: &AppWindow, platform: Box<dyn Platform>) -> Rc<App> {
        let year_max = current_year();
        let legacy = platform.legacy_prefs().map(|xml| legacy::parse_shared_prefs(&xml));
        let cfg = Arc::new(ConfigStore::open(platform.config_path(), year_max, || {
            legacy.as_ref().map(|p| p.to_config(year_max))
        }));
        let cid_cfg = cfg.clone();
        let client_id = Arc::new(move || {
            let id = cid_cfg.get().client_id;
            if id.trim().is_empty() { BUILTIN_CLIENT_ID.to_owned() } else { id }
        });
        let mut api = MalApi::new(cfg.clone(), client_id);
        // Tests (tools/fakemal.py): at runtime, or baked in at build time for Android
        if let Some(b) = std::env::var("BAKASWIPE_API_BASE").ok().or(option_env!("BAKASWIPE_API_BASE").map(Into::into))
        {
            api.api_base = b;
        }
        if let Some(b) =
            std::env::var("BAKASWIPE_OAUTH_BASE").ok().or(option_env!("BAKASWIPE_OAUTH_BASE").map(Into::into))
        {
            api.oauth_base = b;
        }

        let skipped_store = SkippedStore::new(platform.skipped_path());
        let skipped = skipped_store.load(legacy.as_ref().and_then(|p| p.legacy_skipped()));

        let (writer, jobs) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("mal-writer".into())
            .spawn(move || {
                for job in jobs {
                    job();
                }
            })
            .expect("thread mal-writer");

        let images = Images::new(4, Arc::new(|url, size, px| post(move |a| a.image_ready(url, size, px))));
        let filters = cfg.get().filters;
        let st = State {
            filters,
            rng: Rng::from_entropy(),
            deck: Vec::new(),
            fill_gen: 0,
            filling: false,
            fill_attempts: 0,
            caps: HashMap::new(),
            listed: HashSet::new(),
            seen: HashSet::new(),
            skipped_ids: skipped.iter().map(|a| a.id).collect(),
            skipped,
            last: None,
            user_name: None,
            library: None,
            library_loading: false,
            pending: None,
            editing: None,
            top_id: None,
            next_id: None,
        };
        let app = Rc::new(App {
            ui: ui.as_weak(),
            platform,
            cfg,
            api: Arc::new(api),
            skipped_store,
            images,
            writer,
            session: Cell::new(0),
            st: RefCell::new(st),
            top_model: RefCell::new(Rc::new(VecModel::default())),
            next_model: RefCell::new(Rc::new(VecModel::default())),
            entries: Rc::new(VecModel::default()),
            redirect_timer: slint::Timer::default(),
        });
        let g = ui.global::<AppState>();
        g.set_entries(ModelRc::from(app.entries.clone()));
        g.set_version(env!("CARGO_PKG_VERSION").into());
        g.set_redirect_uri(mal::REDIRECT.into());
        g.set_desktop(app.platform.desktop());
        g.set_max_year(year_max + 1);
        app
    }

    fn start(self: &Rc<Self>) {
        let c = self.cfg.get();
        let cid = if c.client_id.is_empty() { BUILTIN_CLIENT_ID.to_owned() } else { c.client_id.clone() };
        self.with_ui(|_, g| {
            g.set_client_id(cid.into());
            g.set_logged_in(c.logged_in());
        });
        self.render_filters();
        self.render_skipped_count();
        self.render_deck();
        self.render_lists();
        self.redirect_timer.start(slint::TimerMode::Repeated, Duration::from_millis(250), || {
            with_app(|a| {
                if let Some(url) = a.platform.take_redirect() {
                    a.handle_redirect(&url);
                }
            })
        });
        if c.logged_in() {
            self.bootstrap();
        }
    }

    fn with_ui(&self, f: impl FnOnce(&AppWindow, &AppState)) {
        if let Some(ui) = self.ui.upgrade() {
            let g = ui.global::<AppState>();
            f(&ui, &g);
        }
    }

    fn logged_in(&self) -> bool {
        self.cfg.get().logged_in()
    }

    fn toast(&self, msg: impl Into<SharedString>) {
        let msg = msg.into();
        self.with_ui(|_, g| {
            g.set_toast(msg);
            g.set_toast_tick(g.get_toast_tick() + 1);
        });
    }

    /// Readable message, or None if the error was handled (expired session => logout).
    fn describe(self: &Rc<Self>, e: MalError) -> Option<String> {
        if e == MalError::AuthExpired {
            self.logout();
            self.with_ui(|_, g| g.set_auth_error(e.to_string().into()));
            return None;
        }
        Some(view::short(&e.to_string()))
    }

    /// MAL write, run in order on the writer thread.
    fn write<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&Rc<App>, T) + Send + 'static,
    ) {
        let _ = self.writer.send(Box::new(move || {
            let r = work();
            post(move |a| done(a, r));
        }));
    }

    // ================= Login =================

    fn login(self: &Rc<Self>, client_id: &str) {
        let cid = client_id.trim().to_owned();
        if cid.is_empty() {
            self.with_ui(|_, g| g.set_auth_error("Enter your MAL Client ID".into()));
            return;
        }
        let (verifier, state) = match (rng::secure_string(128), rng::secure_string(24)) {
            (Ok(v), Ok(s)) => (v, s),
            _ => {
                self.with_ui(|_, g| g.set_auth_error("System randomness unavailable".into()));
                return;
            }
        };
        let url = mal::auth_url(&self.api.oauth_base, &cid, &verifier, &state);
        self.cfg.update(|c| {
            c.client_id = cid;
            c.pkce_verifier = verifier;
            c.pkce_state = state;
        });
        let err = match self.platform.open_url(&url) {
            Ok(()) => String::new(),
            Err(e) => format!("Couldn't open the browser: {e}"),
        };
        self.with_ui(|_, g| g.set_auth_error(err.into()));
    }

    fn handle_redirect(self: &Rc<Self>, url: &str) {
        if !url.starts_with(mal::REDIRECT) {
            return;
        }
        let Some(code) = mal::query_param(url, "code") else {
            let msg = mal::query_param(url, "error_description")
                .or_else(|| mal::query_param(url, "error"))
                .unwrap_or_else(|| "Sign-in cancelled".into());
            self.with_ui(|_, g| g.set_auth_error(msg.into()));
            return;
        };
        let c = self.cfg.get();
        if c.pkce_verifier.is_empty() || mal::query_param(url, "state").as_deref() != Some(c.pkce_state.as_str()) {
            self.with_ui(|_, g| g.set_auth_error("Unexpected sign-in response, please try again".into()));
            return;
        }
        self.with_ui(|_, g| {
            g.set_auth_busy(true);
            g.set_auth_error("".into());
        });
        let api = self.api.clone();
        let verifier = c.pkce_verifier;
        bg(
            move || api.exchange_code(&code, &verifier),
            |a, r| {
                a.with_ui(|_, g| g.set_auth_busy(false));
                match r {
                    Ok(()) => {
                        a.cfg.update(|c| {
                            c.pkce_verifier.clear();
                            c.pkce_state.clear();
                        });
                        a.with_ui(|_, g| {
                            g.set_auth_error("".into());
                            g.set_tab(0);
                            g.set_logged_in(true);
                        });
                        a.bootstrap();
                    }
                    Err(e) => a.with_ui(|_, g| g.set_auth_error(view::short(&e.to_string()).into())),
                }
            },
        );
    }

    fn logout(self: &Rc<Self>) {
        self.cfg.update(|c: &mut Config| {
            c.access_token.clear();
            c.refresh_token.clear();
        });
        self.session.set(self.session.get() + 1);
        {
            let mut st = self.st.borrow_mut();
            st.fill_gen += 1;
            st.filling = false;
            st.deck.clear();
            st.listed.clear();
            st.seen.clear();
            st.library = None;
            st.library_loading = false;
            st.user_name = None;
            st.last = None;
            st.pending = None;
            st.editing = None;
        }
        self.with_ui(|_, g| {
            g.set_logged_in(false);
            g.set_tab(0);
            g.set_swipe_dialog(0);
            g.set_edit_open(false);
            g.set_deck_loading(false);
            g.set_deck_error("".into());
            g.set_library_loading(false);
            g.set_user_name("".into());
        });
        self.render_deck();
        self.render_lists();
        self.render_stats();
    }

    fn bootstrap(self: &Rc<Self>) {
        self.with_ui(|_, g| g.set_deck_error("".into()));
        let api = self.api.clone();
        let session = self.session.get();
        bg(
            move || -> Result<(String, Vec<u32>), MalError> {
                let name = api.me()?;
                let ids = api.my_list(false)?.into_iter().map(|e| e.anime.id).collect();
                Ok((name, ids))
            },
            move |a, r| {
                if a.session.get() != session {
                    return;
                }
                match r {
                    Ok((name, ids)) => {
                        {
                            let mut st = a.st.borrow_mut();
                            st.user_name = Some(name.clone());
                            st.listed = ids.into_iter().collect();
                        }
                        a.with_ui(|_, g| g.set_user_name(name.into()));
                        a.render_stats();
                        a.refill(false);
                    }
                    Err(e) => {
                        if let Some(msg) = a.describe(e) {
                            a.with_ui(|_, g| g.set_deck_error(msg.into()));
                        }
                    }
                }
            },
        );
    }

    fn retry(self: &Rc<Self>) {
        if self.st.borrow().user_name.is_none() {
            self.bootstrap();
        } else {
            self.refill(true);
        }
    }

    // ================= Deck =================

    fn refill(self: &Rc<Self>, force: bool) {
        if !self.logged_in() {
            return;
        }
        {
            let mut st = self.st.borrow_mut();
            if st.filling || (!force && st.deck.len() >= DECK_LOW) {
                return;
            }
            st.filling = true;
            st.fill_attempts = 0;
        }
        self.with_ui(|_, g| {
            g.set_deck_loading(true);
            g.set_deck_error("".into());
        });
        self.fill_step();
    }

    fn fill_step(self: &Rc<Self>) {
        let (q, nsfw, generation) = {
            let mut st = self.st.borrow_mut();
            st.fill_attempts += 1;
            let State { filters, rng, caps, .. } = &mut *st;
            (deck::plan(filters, rng, caps), filters.nsfw, st.fill_gen)
        };
        let api = self.api.clone();
        let session = self.session.get();
        bg(
            move || {
                let batch = match &q {
                    DeckQuery::Ranking { kind, offset, limit } => api.ranking(kind, *limit, *offset, nsfw),
                    DeckQuery::Season { year, season, limit } => api.season(*year, season, *limit, nsfw),
                };
                batch.map(|b| (q, b))
            },
            move |a, r| a.fill_result(session, generation, r),
        );
    }

    fn fill_result(self: &Rc<Self>, session: u64, generation: u64, r: Result<(DeckQuery, Vec<Anime>), MalError>) {
        if session != self.session.get() || generation != self.st.borrow().fill_gen {
            return;
        }
        let batch = match r {
            Ok(b) => b,
            Err(e) => {
                self.st.borrow_mut().filling = false;
                self.with_ui(|_, g| g.set_deck_loading(false));
                if let Some(msg) = self.describe(e) {
                    if self.st.borrow().deck.is_empty() {
                        self.with_ui(|_, g| g.set_deck_error(msg.into()));
                    } else {
                        self.toast(msg);
                    }
                }
                return;
            }
        };
        let again = {
            let mut st = self.st.borrow_mut();
            let (q, batch) = batch;
            if let DeckQuery::Ranking { kind, offset, limit } = &q
                && let Some(cap) = deck::cap_after(*offset, *limit, batch.len())
            {
                let c = st.caps.entry(kind.clone()).or_insert(u32::MAX);
                *c = (*c).min(cap);
            }
            let State { filters, listed, seen, skipped_ids, deck: d, rng, .. } = &mut *st;
            let mut fresh = deck::fresh(batch, filters, |id| {
                listed.contains(&id) || seen.contains(&id) || skipped_ids.contains(&id) || d.iter().any(|a| a.id == id)
            });
            rng.shuffle(&mut fresh);
            fresh.truncate(PER_BATCH);
            seen.extend(fresh.iter().map(|a| a.id));
            d.extend(fresh);
            let again = d.len() < DECK_TARGET && st.fill_attempts < FILL_ATTEMPTS;
            if !again {
                st.filling = false;
            }
            again
        };
        self.render_deck();
        if again {
            self.fill_step();
            return;
        }
        let empty = self.st.borrow().deck.is_empty();
        self.with_ui(|_, g| {
            g.set_deck_loading(false);
            if empty {
                g.set_deck_error("No anime found with these filters, try widening them a bit 🤷".into());
            }
        });
    }

    fn render_deck(&self) {
        let st = self.st.borrow();
        let en = st.filters.english_titles;
        for a in st.deck.iter().take(4) {
            self.images.request(a.picture.as_deref().unwrap_or(""), Size::Card);
        }
        let make = |a: &Anime| view::card(a, en, self.images.get(a.picture.as_deref().unwrap_or(""), Size::Card));
        let top = st.deck.first();
        let next = st.deck.get(1);
        let (top_id, next_id) = (top.map(|a| a.id), next.map(|a| a.id));
        // New model => new card instance (position reset)
        let new_top =
            (top_id != st.top_id).then(|| Rc::new(VecModel::from(top.map(make).into_iter().collect::<Vec<_>>())));
        let new_next =
            (next_id != st.next_id).then(|| Rc::new(VecModel::from(next.map(make).into_iter().collect::<Vec<_>>())));
        let can_undo = st.last.is_some();
        let subtitle = view::deck_subtitle(&st.filters);
        drop(st);
        {
            let mut st = self.st.borrow_mut();
            st.top_id = top_id;
            st.next_id = next_id;
        }
        self.with_ui(|_, g| {
            if let Some(m) = new_top {
                g.set_top_cards(ModelRc::from(m.clone()));
                *self.top_model.borrow_mut() = m;
            }
            if let Some(m) = new_next {
                g.set_next_cards(ModelRc::from(m.clone()));
                *self.next_model.borrow_mut() = m;
            }
            g.set_can_undo(can_undo);
            g.set_deck_subtitle(subtitle.into());
        });
    }

    /// English titles toggled: the displayed cards are rebuilt.
    fn rebuild_cards(&self) {
        let mut st = self.st.borrow_mut();
        st.top_id = None;
        st.next_id = None;
    }

    // ================= Swipe =================

    fn request_swipe(&self, dir: i32) {
        if self.st.borrow().deck.is_empty() {
            return;
        }
        self.with_ui(|_, g| {
            if g.get_swipe_dialog() != 0 || g.get_edit_open() {
                return;
            }
            g.set_fly_dir(dir);
            g.set_fly_tick(g.get_fly_tick() + 1);
        });
    }

    fn swiped(self: &Rc<Self>, dir: i32) {
        let Some(a) = self.st.borrow().deck.first().cloned() else { return };
        match dir {
            0 => self.mark_skipped(a),
            1 | 2 => {
                let title = a.display_title(self.st.borrow().filters.english_titles).to_owned();
                self.st.borrow_mut().pending = Some(a);
                self.with_ui(|_, g| {
                    g.set_dialog_title(title.into());
                    g.set_swipe_dialog(dir);
                });
            }
            _ => {}
        }
    }

    fn close_swipe_dialog(&self) -> Option<Anime> {
        self.with_ui(|_, g| g.set_swipe_dialog(0));
        self.st.borrow_mut().pending.take()
    }

    fn cancel_dialog(&self) {
        self.close_swipe_dialog();
        self.with_ui(|_, g| g.set_reset_tick(g.get_reset_tick() + 1));
    }

    fn confirm_completed(self: &Rc<Self>, score: i32) {
        let Some(a) = self.close_swipe_dialog() else { return };
        mal::debug(|| format!("ui: swipe right confirmed, anime {} score {score}", a.id));
        let watched = (a.episodes > 0).then_some(a.episodes);
        self.swipe_write(a, MalStatus::Completed, Some(score.clamp(0, 10) as u8), watched);
    }

    fn pick_status(self: &Rc<Self>, s: i32) {
        let Some(a) = self.close_swipe_dialog() else { return };
        mal::debug(|| format!("ui: swipe up, anime {} status index {s}", a.id));
        match MalStatus::ALL.get(s as usize) {
            Some(st) if s > 0 => self.swipe_write(a, *st, None, None),
            _ => self.with_ui(|_, g| g.set_reset_tick(g.get_reset_tick() + 1)),
        }
    }

    fn mark_skipped(self: &Rc<Self>, a: Anime) {
        {
            let mut st = self.st.borrow_mut();
            st.deck.retain(|x| x.id != a.id);
            st.last = Some((a.clone(), None));
        }
        self.add_skipped(a);
        self.render_deck();
        self.refill(false);
    }

    fn swipe_write(self: &Rc<Self>, a: Anime, status: MalStatus, score: Option<u8>, watched: Option<u32>) {
        {
            let mut st = self.st.borrow_mut();
            st.deck.retain(|x| x.id != a.id);
            st.listed.insert(a.id);
            st.last = Some((a.clone(), Some(status)));
        }
        self.render_deck();
        self.refill(false);
        let api = self.api.clone();
        let session = self.session.get();
        let id = a.id;
        self.write(
            move || api.update_status(id, status, score, watched),
            move |app, r| {
                let Err(e) = r else { return };
                if app.session.get() != session {
                    return;
                }
                {
                    let mut st = app.st.borrow_mut();
                    st.listed.remove(&a.id);
                    if st.last.as_ref().is_some_and(|(l, _)| l.id == a.id) {
                        st.last = None;
                    }
                    // Already put back in the deck if the swipe was undone in the meantime
                    if !st.deck.iter().any(|x| x.id == a.id) {
                        st.deck.insert(0, a);
                    }
                }
                app.render_deck();
                if let Some(msg) = app.describe(e) {
                    app.toast(format!("MAL update failed: {msg}"));
                }
            },
        );
    }

    fn undo(self: &Rc<Self>) {
        let Some((a, status)) = self.st.borrow_mut().last.take() else { return };
        mal::debug(|| format!("ui: undo, anime {}", a.id));
        if status.is_none() {
            self.remove_skipped(a.id);
        } else {
            self.st.borrow_mut().listed.remove(&a.id);
            let api = self.api.clone();
            let id = a.id;
            self.write(
                move || api.delete_status(id),
                |app, r| {
                    if let Err(e) = r
                        && let Some(msg) = app.describe(e)
                    {
                        app.toast(format!("Undo failed: {msg}"));
                    }
                },
            );
        }
        {
            let mut st = self.st.borrow_mut();
            if !st.deck.iter().any(|x| x.id == a.id) {
                st.deck.insert(0, a);
            }
        }
        self.render_deck();
    }

    // ================= Filters =================

    fn render_filters(&self) {
        let f = self.st.borrow().filters.clone();
        self.with_ui(|_, g| g.set_applied_filters(view::filters_data(&f)));
    }

    fn apply_filters(self: &Rc<Self>, d: crate::FiltersData) {
        let english_changed;
        {
            let mut st = self.st.borrow_mut();
            let f = view::filters_from(&d, &st.filters);
            // Ranking ends depend on NSFW (fewer entries without it)
            if f.nsfw != st.filters.nsfw {
                st.caps.clear();
            }
            english_changed = f.english_titles != st.filters.english_titles;
            st.filters = f.clone();
            st.fill_gen += 1;
            st.filling = false;
            let ids: Vec<u32> = st.deck.drain(..).map(|a| a.id).collect();
            for id in ids {
                st.seen.remove(&id);
            }
            self.cfg.update(|c| c.filters = f);
        }
        if english_changed {
            self.rebuild_cards();
            self.render_lists();
        }
        self.render_filters();
        self.render_deck();
        self.with_ui(|_, g| g.set_deck_loading(false));
        self.refill(true);
        self.toast("Filters applied");
    }

    // ================= Lists =================

    fn tab_changed(self: &Rc<Self>, tab: i32) {
        match tab {
            1 => {
                self.render_lists();
                self.load_library();
            }
            2 => {
                self.render_stats();
                if self.st.borrow().library.is_none() {
                    self.load_library();
                }
            }
            _ => {}
        }
    }

    fn load_library(self: &Rc<Self>) {
        if !self.logged_in() {
            return;
        }
        {
            let mut st = self.st.borrow_mut();
            if st.library_loading {
                return;
            }
            st.library_loading = true;
        }
        self.with_ui(|_, g| g.set_library_loading(true));
        let api = self.api.clone();
        let session = self.session.get();
        bg(
            move || api.my_list(true),
            move |a, r| {
                if a.session.get() != session {
                    return;
                }
                a.st.borrow_mut().library_loading = false;
                a.with_ui(|_, g| g.set_library_loading(false));
                match r {
                    Ok(lib) => {
                        {
                            let mut st = a.st.borrow_mut();
                            st.listed = lib.iter().map(|e| e.anime.id).collect();
                            st.library = Some(lib);
                        }
                        a.render_lists();
                        a.render_stats();
                    }
                    Err(e) => {
                        if let Some(msg) = a.describe(e) {
                            a.toast(format!("Couldn't load your list: {msg}"));
                        }
                    }
                }
            },
        );
    }

    fn current_tab_entries(&self) -> Vec<ListEntry> {
        let st = self.st.borrow();
        let (tab, sort, query) = self
            .ui
            .upgrade()
            .map(|ui| {
                let g = ui.global::<AppState>();
                (g.get_list_tab().max(0) as usize, g.get_list_sort().max(0) as usize, g.get_list_query().to_string())
            })
            .unwrap_or_default();
        let en = st.filters.english_titles;
        if tab == SKIPPED_TAB {
            let all: Vec<ListEntry> = st.skipped.iter().map(view::skipped_entry).collect();
            view::select(all.iter(), &query, sort.min(view::SORTS - 1), true, en).into_iter().cloned().collect()
        } else {
            let status = MalStatus::ALL.get(tab).copied();
            let lib = st.library.as_deref().unwrap_or_default();
            view::select(lib.iter().filter(|e| e.status == status), &query, sort, false, en)
                .into_iter()
                .cloned()
                .collect()
        }
    }

    fn render_lists(&self) {
        let tabs: Vec<TabData> = {
            let st = self.st.borrow();
            let lib = st.library.as_deref().unwrap_or_default();
            MalStatus::ALL
                .iter()
                .map(|s| TabData {
                    label: s.label().into(),
                    count: lib.iter().filter(|e| e.status == Some(*s)).count() as i32,
                })
                .chain(std::iter::once(TabData { label: "Not watched".into(), count: st.skipped.len() as i32 }))
                .collect()
        };
        let en = self.st.borrow().filters.english_titles;
        let rows: Vec<EntryData> = self
            .current_tab_entries()
            .iter()
            .map(|e| view::entry(e, en, self.images.get(e.anime.picture.as_deref().unwrap_or(""), Size::Thumb)))
            .collect();
        self.entries.set_vec(rows);
        self.with_ui(|_, g| g.set_list_tabs(ModelRc::new(VecModel::from(tabs))));
    }

    fn edit_entry(&self, id: i32) {
        let Some(e) = self.current_tab_entries().into_iter().find(|e| e.anime.id as i32 == id) else { return };
        let en = self.st.borrow().filters.english_titles;
        let status = e.status.and_then(|s| MalStatus::ALL.iter().position(|x| *x == s)).unwrap_or(0);
        self.with_ui(|_, g| {
            g.set_edit_title(e.anime.display_title(en).into());
            g.set_edit_is_skipped(e.status.is_none());
            g.set_edit_status(status as i32);
            g.set_edit_score(e.score.into());
            g.set_edit_open(true);
        });
        self.st.borrow_mut().editing = Some(e);
    }

    fn cancel_edit(&self) {
        self.st.borrow_mut().editing = None;
        self.with_ui(|_, g| g.set_edit_open(false));
    }

    /// status 0..4 = MalStatus::ALL, 5 = remove (from MAL, or from Not watched for a local entry).
    fn save_edit(self: &Rc<Self>, status: i32, score: i32) {
        let Some(e) = self.st.borrow_mut().editing.take() else { return };
        mal::debug(|| format!("ui: edit saved, anime {} status index {status} score {score}", e.anime.id));
        self.with_ui(|_, g| g.set_edit_open(false));
        let status = MalStatus::ALL.get(status.max(0) as usize).copied();
        let a = e.anime;
        let was_skipped = e.status.is_none();
        if was_skipped && status.is_none() {
            self.remove_skipped(a.id);
            return;
        }
        let api = self.api.clone();
        let session = self.session.get();
        let (id, eps) = (a.id, a.episodes);
        let score = score.clamp(0, 10) as u8;
        self.write(
            move || match status {
                None => api.delete_status(id),
                Some(s) => {
                    let watched = (s == MalStatus::Completed && eps > 0).then_some(eps);
                    api.update_status(id, s, Some(score), watched)
                }
            },
            move |app, r| {
                if app.session.get() != session {
                    return;
                }
                match r {
                    Ok(()) => {
                        if status.is_none() {
                            // Removed from MAL => goes to Not watched so it doesn't come back in the deck
                            app.st.borrow_mut().listed.remove(&a.id);
                            app.add_skipped(a);
                        } else {
                            app.st.borrow_mut().listed.insert(a.id);
                            // Removed from Not watched only once the MAL write succeeded
                            if was_skipped {
                                app.remove_skipped(a.id);
                            }
                        }
                        app.load_library();
                    }
                    Err(e) => {
                        if let Some(msg) = app.describe(e) {
                            app.toast(format!("Failed: {msg}"));
                        }
                    }
                }
            },
        );
    }

    // ================= Stats =================

    fn render_stats(&self) {
        let st = self.st.borrow();
        let title = st.user_name.as_ref().map_or("Stats".to_owned(), |n| format!("{n}'s stats"));
        let stats = st.library.as_deref().map(|lib| view::stats(lib, st.skipped.len()));
        drop(st);
        self.with_ui(|_, g| {
            g.set_stats_title(title.into());
            g.set_stats_ready(stats.is_some());
            let Some(s) = stats else { return };
            g.set_stat_count(s.count.into());
            g.set_stat_mean(s.mean.into());
            g.set_stat_episodes(s.episodes.into());
            g.set_stat_status(ModelRc::new(VecModel::from(s.status)));
            g.set_stat_bars(ModelRc::new(VecModel::from(s.bars)));
            g.set_stat_has_scores(s.has_scores);
            g.set_stat_top_score(s.top_score.into());
            g.set_stat_genres(ModelRc::new(VecModel::from(s.genres)));
            g.set_stat_decades(ModelRc::new(VecModel::from(s.decades)));
        });
    }

    // ================= Not watched (local) =================

    fn set_skipped(&self, list: Vec<Anime>) {
        {
            let mut st = self.st.borrow_mut();
            st.skipped_ids = list.iter().map(|a| a.id).collect();
            st.skipped = list.clone();
        }
        self.skipped_store.save(list);
        self.render_skipped_count();
        let tab = self.ui.upgrade().map_or(0, |ui| ui.global::<AppState>().get_tab());
        match tab {
            1 => self.render_lists(),
            2 => self.render_stats(),
            _ => {}
        }
    }

    fn render_skipped_count(&self) {
        let n = self.st.borrow().skipped.len() as i32;
        self.with_ui(|_, g| g.set_skipped_count(n));
    }

    fn add_skipped(&self, a: Anime) {
        let id = a.id;
        let mut list = vec![a];
        list.extend(self.st.borrow().skipped.iter().filter(|x| x.id != id).cloned());
        self.set_skipped(list);
    }

    fn remove_skipped(&self, id: u32) {
        if !self.st.borrow().skipped_ids.contains(&id) {
            return;
        }
        let list = self.st.borrow().skipped.iter().filter(|x| x.id != id).cloned().collect();
        self.set_skipped(list);
    }

    fn clear_skipped(&self) {
        self.set_skipped(Vec::new());
        self.toast("Not watched list cleared");
    }

    // ================= Posters =================

    /// A visible list row wants its poster (called while the row is being created: deferred).
    fn need_image(&self, url: SharedString) {
        slint::Timer::single_shot(Duration::ZERO, move || {
            with_app(|a| match a.images.get(&url, Size::Thumb) {
                Some(img) => a.set_row_images(&url, &img),
                None => a.images.request(&url, Size::Thumb),
            })
        });
    }

    fn set_row_images(&self, url: &str, img: &slint::Image) {
        for i in 0..self.entries.row_count() {
            if let Some(mut row) = self.entries.row_data(i)
                && row.poster_url == url
                && row.poster.size().width == 0
            {
                row.poster = img.clone();
                self.entries.set_row_data(i, row);
            }
        }
    }

    fn image_ready(&self, url: String, size: Size, px: Option<Pixels>) {
        let Some(img) = self.images.finished(url.clone(), size, px) else { return };
        match size {
            Size::Thumb => self.set_row_images(&url, &img),
            Size::Card => {
                for m in [self.top_model.borrow().clone(), self.next_model.borrow().clone()] {
                    for i in 0..m.row_count() {
                        if let Some(mut c) = m.row_data(i)
                            && c.poster_url == url.as_str()
                        {
                            c.poster = img.clone();
                            m.set_row_data(i, c);
                        }
                    }
                }
            }
        }
    }
}

/// Wires the UI callbacks (they find the app through the thread-local).
fn wire(ui: &AppWindow) {
    let g = ui.global::<AppState>();
    g.on_login(|cid| with_app(|a| a.login(&cid)));
    g.on_tab_changed(|t| with_app(|a| a.tab_changed(t)));
    g.on_minimize(|| with_app(|a| a.platform.minimize()));
    g.on_need_image(|url| with_app(|a| a.need_image(url)));
    g.on_swiped(|d| with_app(|a| a.swiped(d)));
    g.on_request_swipe(|d| with_app(|a| a.request_swipe(d)));
    g.on_undo(|| with_app(|a| a.undo()));
    g.on_retry(|| with_app(|a| a.retry()));
    g.on_confirm_completed(|s| with_app(|a| a.confirm_completed(s)));
    g.on_pick_status(|s| with_app(|a| a.pick_status(s)));
    g.on_cancel_dialog(|| with_app(|a| a.cancel_dialog()));
    g.on_list_changed(|| with_app(|a| a.render_lists()));
    g.on_refresh_library(|| with_app(|a| a.load_library()));
    g.on_edit_entry(|id| with_app(|a| a.edit_entry(id)));
    g.on_save_edit(|s, n| with_app(|a| a.save_edit(s, n)));
    g.on_cancel_edit(|| with_app(|a| a.cancel_edit()));
    g.on_apply_filters(|f| with_app(|a| a.apply_filters(f)));
    g.on_logout(|| with_app(|a| a.logout()));
    g.on_clear_skipped(|| with_app(|a| a.clear_skipped()));
}
