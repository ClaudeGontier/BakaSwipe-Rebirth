//! Affiches : téléchargement + décodage sur quelques threads, cache sur le thread UI.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Size {
    /// Vignette des listes (54×76 px logiques).
    Thumb,
    /// Carte de swipe.
    Card,
}

impl Size {
    fn bounds(self) -> (u32, u32) {
        match self {
            Size::Thumb => (162, 228),
            Size::Card => (720, 1024),
        }
    }
    fn capacity(self) -> usize {
        match self {
            Size::Thumb => 400,
            Size::Card => 24,
        }
    }
}

type Key = (String, Size);
pub type Pixels = SharedPixelBuffer<Rgba8Pixel>;
type Deliver = dyn Fn(String, Size, Option<Pixels>) + Send + Sync;

const MAX_QUEUE: usize = 120;
const MAX_BYTES: u64 = 8 << 20;

struct Queue {
    jobs: Mutex<Vec<Key>>,
    ready: Condvar,
}

pub struct Images {
    queue: Arc<Queue>,
    cache: RefCell<HashMap<Key, Image>>,
    order: RefCell<VecDeque<Key>>,
    pending: RefCell<HashSet<Key>>,
}

impl Images {
    /// `deliver` est appelé depuis un thread de travail : il doit renvoyer sur le thread UI.
    pub fn new(threads: usize, deliver: Arc<Deliver>) -> Images {
        let queue = Arc::new(Queue { jobs: Mutex::new(Vec::new()), ready: Condvar::new() });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_global(Some(Duration::from_secs(40)))
            .build()
            .into();
        for i in 0..threads {
            let (queue, agent, deliver) = (queue.clone(), agent.clone(), deliver.clone());
            std::thread::Builder::new()
                .name(format!("poster-{i}"))
                .spawn(move || {
                    loop {
                        let (url, size) = {
                            let mut jobs = queue.jobs.lock().unwrap();
                            loop {
                                // LIFO : les dernières demandées sont celles à l'écran
                                if let Some(k) = jobs.pop() {
                                    break k;
                                }
                                jobs = queue.ready.wait(jobs).unwrap();
                            }
                        };
                        let px = load(&agent, &url, size);
                        if let Err(e) = &px {
                            eprintln!("affiche {url} : {e}");
                        }
                        deliver(url, size, px.ok());
                    }
                })
                .expect("thread affiches");
        }
        Images { queue, cache: Default::default(), order: Default::default(), pending: Default::default() }
    }

    pub fn get(&self, url: &str, size: Size) -> Option<Image> {
        if url.is_empty() {
            return None;
        }
        self.cache.borrow().get(&(url.to_owned(), size)).cloned()
    }

    /// Demande le chargement (sans effet si déjà en cache ou en cours).
    pub fn request(&self, url: &str, size: Size) {
        if url.is_empty() {
            return;
        }
        let key = (url.to_owned(), size);
        if self.cache.borrow().contains_key(&key) || !self.pending.borrow_mut().insert(key.clone()) {
            return;
        }
        let mut jobs = self.queue.jobs.lock().unwrap();
        jobs.push(key);
        if jobs.len() > MAX_QUEUE {
            // Les plus anciennes ne sont plus à l'écran : on les oublie (redemandées si besoin)
            let extra = jobs.len() - MAX_QUEUE;
            let dropped: Vec<Key> = jobs.drain(..extra).collect();
            let mut pending = self.pending.borrow_mut();
            for k in dropped {
                pending.remove(&k);
            }
        }
        drop(jobs);
        self.queue.ready.notify_one();
    }

    /// Résultat d'un thread de travail (thread UI). Retourne l'image si elle a pu être chargée.
    pub fn finished(&self, url: String, size: Size, px: Option<Pixels>) -> Option<Image> {
        let key = (url, size);
        self.pending.borrow_mut().remove(&key);
        let img = Image::from_rgba8(px?);
        let mut cache = self.cache.borrow_mut();
        let mut order = self.order.borrow_mut();
        if cache.insert(key.clone(), img.clone()).is_none() {
            order.push_back(key);
        }
        while order.iter().filter(|k| k.1 == size).count() > size.capacity() {
            let i = order.iter().position(|k| k.1 == size).unwrap();
            let old = order.remove(i).unwrap();
            cache.remove(&old);
        }
        Some(img)
    }
}

fn load(agent: &ureq::Agent, url: &str, size: Size) -> Result<Pixels, String> {
    let bytes = agent
        .get(url)
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .with_config()
        .limit(MAX_BYTES)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
    let (w, h) = size.bounds();
    let img = if img.width() > w || img.height() > h { img.thumbnail(w, h) } else { img };
    let rgba = img.into_rgba8();
    Ok(SharedPixelBuffer::clone_from_slice(rgba.as_raw(), rgba.width(), rgba.height()))
}
