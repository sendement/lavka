//! Icons and screenshots as textures: read (or fetched, and kept in the
//! cache) on worker threads, the latest asked for first.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use egui::{ColorImage, TextureFilter, TextureHandle, TextureOptions};

use crate::catalog::Art;

/// A picture and how many pixels its longer side may take.
type Key = (Art, u32);

enum Slot {
    Loading,
    Ready(TextureHandle, Instant),
    Failed(Instant),
}

pub struct Images {
    ctx: egui::Context,
    queue: Arc<(Mutex<Vec<Key>>, Condvar)>,
    done: Receiver<(Key, Option<ColorImage>)>,
    map: HashMap<Key, Slot>,
    swept: Instant,
}

const KEEP: Duration = Duration::from_secs(60);
const AGAIN: Duration = Duration::from_secs(60);
/// A picture from the network, at most.
const MOST: u64 = 20 * 1024 * 1024;

impl Images {
    pub fn new(ctx: egui::Context) -> Self {
        let queue: Arc<(Mutex<Vec<Key>>, Condvar)> = Arc::default();
        let (tx, done) = crossbeam_channel::unbounded();
        for i in 0..4 {
            let (q, tx, ctx) = (queue.clone(), tx.clone(), ctx.clone());
            let work = move || loop {
                let key = {
                    let (m, cv) = &*q;
                    let mut g = m.lock().unwrap();
                    loop {
                        match g.pop() {
                            Some(k) => break k,
                            None => g = cv.wait(g).unwrap(),
                        }
                    }
                };
                let img = load(&key);
                if tx.send((key, img)).is_err() {
                    return;
                }
                ctx.request_repaint();
            };
            std::thread::Builder::new().name(format!("lavka-img{i}")).spawn(work).expect("a thread for pictures");
        }
        Images { ctx, queue, done, map: HashMap::new(), swept: Instant::now() }
    }

    pub fn pump(&mut self) {
        // A few a frame: each goes to the graphics card.
        for (key, img) in self.done.try_iter().take(12).collect::<Vec<_>>() {
            let slot = match img {
                Some(img) => {
                    let opts = TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR };
                    Slot::Ready(self.ctx.load_texture("art", img, opts), Instant::now())
                }
                None => Slot::Failed(Instant::now()),
            };
            self.map.insert(key, slot);
        }
        if !self.done.is_empty() {
            self.ctx.request_repaint();
        }
        if self.swept.elapsed() > Duration::from_secs(10) {
            self.swept = Instant::now();
            self.map.retain(|_, s| match s {
                Slot::Loading => true,
                Slot::Ready(_, t) => t.elapsed() < KEEP,
                Slot::Failed(t) => t.elapsed() < AGAIN,
            });
        }
    }

    /// The texture, if it is ready; asks for it otherwise.
    pub fn get(&mut self, art: &Art, px: u32) -> Option<TextureHandle> {
        let key = (art.clone(), px);
        match self.map.get_mut(&key) {
            Some(Slot::Ready(h, t)) => {
                *t = Instant::now();
                Some(h.clone())
            }
            Some(_) => None,
            None => {
                self.map.insert(key.clone(), Slot::Loading);
                self.queue.0.lock().unwrap().push(key);
                self.queue.1.notify_one();
                None
            }
        }
    }

    pub fn failed(&self, art: &Art, px: u32) -> bool {
        matches!(self.map.get(&(art.clone(), px)), Some(Slot::Failed(_)))
    }
}

fn load(key: &Key) -> Option<ColorImage> {
    let bytes = match &key.0 {
        Art::File(f) => std::fs::read(f).ok()?,
        Art::Url(u) => fetch(u)?,
    };
    if matches!(&key.0, Art::File(f) if f.extension().is_some_and(|e| e == "svg")) {
        return vector(&bytes, key.1);
    }
    if matches!(&key.0, Art::File(f) if f.extension().is_some_and(|e| e == "jxl")) {
        return jxl(&bytes);
    }
    let img = image::load_from_memory(&bytes).ok()?;
    let img = if img.width().max(img.height()) > key.1 { img.resize(key.1, key.1, image::imageops::FilterType::Triangle) } else { img }.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()))
}

fn vector(bytes: &[u8], px: u32) -> Option<ColorImage> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default()).ok()?;
    let k = px as f32 / tree.size().width().max(tree.size().height());
    let mut map = tiny_skia::Pixmap::new(px, px)?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(k, k), &mut map.as_mut());
    Some(ColorImage::from_rgba_premultiplied([px as usize, px as usize], map.data()))
}

/// Arch's icons are JPEG XL.
fn jxl(bytes: &[u8]) -> Option<ColorImage> {
    let img = jxl_oxide::JxlImage::builder().read(bytes).ok()?;
    let frame = img.render_frame(0).ok()?;
    let mut s = frame.stream();
    let (w, h, n) = (s.width() as usize, s.height() as usize, s.channels() as usize);
    let mut buf = vec![0u8; w * h * n];
    s.write_to_buffer(&mut buf);
    let rgba: Vec<u8> = match n {
        4 => buf,
        3 => buf.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        2 => buf.chunks_exact(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        _ => return None,
    };
    Some(ColorImage::from_rgba_unmultiplied([w, h], &rgba))
}

pub fn cache_root() -> Option<PathBuf> {
    std::env::var_os("LAVKA_CACHE").map(PathBuf::from).or_else(|| Some(dirs::cache_dir()?.join("lavka")))
}

fn cache() -> Option<PathBuf> {
    Some(cache_root()?.join("pictures"))
}

/// A file from the network, of so many bytes at most.
pub fn get(url: &str, most: u64) -> Option<Vec<u8>> {
    // Err: it is there already.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(120))).user_agent("lavka").build().into();
    agent.get(url).call().ok()?.into_body().into_with_config().limit(most).read_to_vec().ok()
}

fn fetch(url: &str) -> Option<Vec<u8>> {
    use sha1::Digest;
    let name: String = sha1::Sha1::digest(url).iter().map(|b| format!("{b:02x}")).collect();
    let file = cache()?.join(name);
    if let Ok(b) = std::fs::read(&file) {
        return Some(b);
    }
    let bytes = get(url, MOST)?;
    std::fs::create_dir_all(file.parent()?).ok()?;
    // Whole or not at all.
    let part = file.with_extension(format!("part{:?}", std::thread::current().id()).replace(['(', ')'], ""));
    if std::fs::write(&part, &bytes).is_ok() {
        let _ = std::fs::rename(&part, &file);
    }
    Some(bytes)
}

/// Pictures not looked at for two months go.
pub fn tidy() {
    let old = Duration::from_secs(60 * 24 * 3600);
    for f in cache().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
        let seen = f.metadata().ok().and_then(|m| m.accessed().ok()).and_then(|t| t.elapsed().ok());
        if seen.is_some_and(|t| t > old) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}
