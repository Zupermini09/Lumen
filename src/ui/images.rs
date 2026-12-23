//! Pictures: fetched by a few workers, kept on disk, and in graphics memory while they are being looked at.

use std::collections::HashMap;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions, Vec2};

const WORKERS: usize = 6;
const MEMORY_LIMIT: usize = 400 << 20;
const DISK_LIMIT: u64 = 500 << 20;
/// Widths pictures are asked for in, so that a slightly resized window does not fetch everything again.
const WIDTHS: [u32; 9] = [120, 200, 320, 480, 720, 1080, 1600, 2160, 3840];

pub fn width_step(pixels: f32) -> u32 {
    WIDTHS.into_iter().find(|w| *w as f32 >= pixels * 0.92).unwrap_or(3840)
}

/// What is made of the file.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Sharp,
    /// Out of focus, for what lies behind glass.
    Soft,
    /// Out of focus and dark, however bright the picture is.
    Glow,
    /// To be seen on a dark page.
    Logo,
}

impl Look {
    /// Sets the keys of the same picture apart.
    fn salt(self) -> u64 {
        match self {
            Look::Sharp => 0,
            Look::Soft => 0x5af7_5af7_5af7_5af7,
            Look::Glow => 0x610e_610e_610e_610e,
            Look::Logo => 0x1060_1060_1060_1060,
        }
    }
}

enum State {
    Waiting,
    Ready { texture: TextureHandle, since: Instant },
    /// Try again after a while.
    Missing(Instant),
}

struct Entry {
    state: State,
    used: Instant,
}

struct Job {
    key: u64,
    url: String,
    look: Look,
}

#[derive(Default)]
struct Queue {
    jobs: Vec<Job>,
    closed: bool,
}

struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
    entries: Mutex<HashMap<u64, Entry>>,
}

pub struct Images {
    shared: Arc<Shared>,
    swept: Instant,
}

impl Images {
    pub fn new(ctx: &Context, folder: PathBuf) -> Self {
        let shared = Arc::new(Shared { queue: Mutex::default(), wake: Condvar::new(), entries: Mutex::default() });
        let _ = fs::create_dir_all(&folder);
        let agent = crate::jellyfin::agent();
        for _ in 0..WORKERS {
            let (shared, folder, agent, ctx) = (shared.clone(), folder.clone(), agent.clone(), ctx.clone());
            std::thread::spawn(move || worker(&shared, &folder, &agent, &ctx));
        }
        std::thread::spawn(move || trim_disk(&folder));
        Self { shared, swept: Instant::now() }
    }

    /// The picture and how long it has been there (for fading in). None while it is on its way, or does not exist.
    pub fn get(&self, url: &str) -> Option<(TextureHandle, f32)> {
        self.find(url, Look::Sharp)
    }

    /// The same picture out of focus, for what lies behind glass.
    pub fn soft(&self, url: &str) -> Option<(TextureHandle, f32)> {
        self.find(url, Look::Soft)
    }

    /// Its colours as a dim light, for the background of a page.
    pub fn glow(&self, url: &str) -> Option<(TextureHandle, f32)> {
        self.find(url, Look::Glow)
    }

    /// A logo that can be seen on black.
    pub fn logo(&self, url: &str) -> Option<(TextureHandle, f32)> {
        self.find(url, Look::Logo)
    }

    pub fn logo_failed(&self, url: &str) -> bool {
        matches!(self.shared.entries.lock().unwrap().get(&(key(url) ^ Look::Logo.salt())), Some(Entry { state: State::Missing(_), .. }))
    }

    fn find(&self, url: &str, look: Look) -> Option<(TextureHandle, f32)> {
        let key = key(url) ^ look.salt();
        let now = Instant::now();
        let mut entries = self.shared.entries.lock().unwrap();
        let entry = entries.get_mut(&key);
        if let Some(entry) = entry {
            entry.used = now;
            match &entry.state {
                State::Ready { texture, since } => return Some((texture.clone(), since.elapsed().as_secs_f32())),
                State::Waiting => return None,
                State::Missing(at) if at.elapsed() < Duration::from_secs(60) => return None,
                State::Missing(_) => {}
            }
        }
        entries.insert(key, Entry { state: State::Waiting, used: now });
        drop(entries);
        self.shared.queue.lock().unwrap().jobs.push(Job { key, url: url.into(), look });
        self.shared.wake.notify_one();
        None
    }

    /// Frees pictures that have not been seen for a while. Call once per frame.
    pub fn sweep(&mut self) {
        if self.swept.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.swept = Instant::now();
        let mut entries = self.shared.entries.lock().unwrap();
        // Scrolled past before it loaded: forget about it, and let it queue again when it comes back.
        let mut queue = self.shared.queue.lock().unwrap();
        queue.jobs.retain(|job| {
            let wanted = entries.get(&job.key).is_some_and(|e| e.used.elapsed() < Duration::from_secs(3));
            if !wanted {
                entries.remove(&job.key);
            }
            wanted
        });
        drop(queue);
        let size = |e: &Entry| if let State::Ready { texture, .. } = &e.state { texture.byte_size() } else { 0 };
        let mut total: usize = entries.values().map(size).sum();
        if total <= MEMORY_LIMIT {
            return;
        }
        let mut old: Vec<(u64, Instant, usize)> = entries.iter().map(|(k, e)| (*k, e.used, size(e))).filter(|e| e.2 > 0 && e.1.elapsed() > Duration::from_secs(3)).collect();
        old.sort_by_key(|e| e.1);
        for (key, _, bytes) in old {
            if total <= MEMORY_LIMIT * 3 / 4 {
                break;
            }
            entries.remove(&key);
            total -= bytes;
        }
    }

    /// There is no such picture.
    pub fn failed(&self, url: &str) -> bool {
        matches!(self.shared.entries.lock().unwrap().get(&key(url)), Some(Entry { state: State::Missing(_), .. }))
    }
}

impl Drop for Images {
    fn drop(&mut self) {
        self.shared.queue.lock().unwrap().closed = true;
        self.shared.wake.notify_all();
    }
}

fn key(url: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    hasher.finish()
}

fn worker(shared: &Shared, folder: &std::path::Path, agent: &ureq::Agent, ctx: &Context) {
    loop {
        let job = {
            let mut queue = shared.queue.lock().unwrap();
            loop {
                if queue.closed {
                    return;
                }
                // Newest first: that is what is on screen now.
                if let Some(job) = queue.jobs.pop() {
                    break job;
                }
                queue = shared.wake.wait(queue).unwrap();
            }
        };
        let file = folder.join(format!("{:016x}", job.key ^ job.look.salt()));
        let state = match load(&file, &job.url, job.look, agent) {
            Some(image) => State::Ready { texture: ctx.load_texture("picture", image, TextureOptions::LINEAR), since: Instant::now() },
            None => State::Missing(Instant::now()),
        };
        if let Some(entry) = shared.entries.lock().unwrap().get_mut(&job.key) {
            entry.state = state;
        }
        ctx.request_repaint();
    }
}

fn load(file: &std::path::Path, url: &str, look: Look, agent: &ureq::Agent) -> Option<ColorImage> {
    let decode = |bytes: &[u8]| match look {
        Look::Sharp => decode(bytes),
        Look::Soft => blurred(bytes),
        Look::Glow => blurred(bytes).map(dimmed),
        Look::Logo => decode(bytes).map(on_black),
    };
    if let Some(image) = fs::read(file).ok().and_then(|bytes| decode(&bytes)) {
        return Some(image);
    }
    let bytes = agent.get(url).call().ok()?.body_mut().with_config().limit(40 << 20).read_to_vec().ok()?;
    let image = decode(&bytes)?;
    // Under another name first, so that a crash cannot leave half a picture.
    let temporary = file.with_extension("part");
    if fs::write(&temporary, &bytes).is_ok() {
        let _ = fs::rename(&temporary, file);
    }
    Some(image)
}

pub fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let image = image::load_from_memory(bytes).ok()?;
    let size = [image.width() as usize, image.height() as usize];
    Some(if image.color().has_alpha() {
        ColorImage::from_rgba_unmultiplied(size, image.to_rgba8().as_raw())
    } else {
        ColorImage::from_rgb(size, image.to_rgb8().as_raw())
    })
}

/// Logos made for white paper become white themselves. Any with a colour or some white in it stay as they are.
fn on_black(mut image: ColorImage) -> ColorImage {
    let dark = |c: &Color32| c.r().max(c.g()).max(c.b()) as f32 <= c.a() as f32 * 0.3;
    let solid = image.pixels().iter().filter(|c| c.a() > 128).count();
    let bright = image.pixels().iter().filter(|c| c.a() > 128 && !dark(c)).count();
    let clear = image.pixels().iter().any(|c| c.a() < 20);
    if clear && solid > 0 && (bright as f32) < solid as f32 * 0.03 {
        for pixel in image.pixels_mut() {
            *pixel = Color32::from_white_alpha(pixel.a());
        }
    }
    image
}

/// Small is enough: there is nothing sharp left in it.
fn blurred(bytes: &[u8]) -> Option<ColorImage> {
    let small = image::load_from_memory(bytes).ok()?.thumbnail(192, 192).to_rgb8();
    let soft = image::imageops::blur(&small, 7.0);
    let size = [soft.width() as usize, soft.height() as usize];
    Some(ColorImage::from_rgb(size, soft.as_raw()))
}

/// The page has to stay dark behind white text, also when the picture is all snow. Its colours get stronger instead.
fn dimmed(mut image: ColorImage) -> ColorImage {
    const MOST: f32 = 24.0;
    let light = |c: &Color32| 0.3 * c.r() as f32 + 0.59 * c.g() as f32 + 0.11 * c.b() as f32;
    let mean = image.pixels().iter().map(light).sum::<f32>() / image.pixels().len().max(1) as f32;
    let scale = (MOST / mean.max(1.0)).min(0.4);
    for pixel in image.pixels_mut() {
        let grey = light(pixel);
        let channel = |v: u8| ((grey + (v as f32 - grey) * 1.5) * scale).clamp(0.0, 70.0) as u8;
        *pixel = Color32::from_rgb(channel(pixel.r()), channel(pixel.g()), channel(pixel.b()));
    }
    image
}

fn trim_disk(folder: &std::path::Path) {
    let Ok(list) = fs::read_dir(folder) else { return };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = list
        .flatten()
        .filter_map(|f| f.metadata().ok().filter(|m| m.is_file()).map(|m| (f.path(), m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH))))
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= DISK_LIMIT {
        return;
    }
    files.sort_by_key(|f| f.2);
    for (path, size, _) in files {
        if total <= DISK_LIMIT / 2 {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
}

/// The part of a picture that fills `area` without distortion. `focus` 0 keeps the top, 0.5 the middle.
pub fn cover(picture: Vec2, area: Vec2, focus: f32) -> eframe::egui::Rect {
    use eframe::egui::{Rect, pos2};
    let (p, a) = (picture.x / picture.y.max(1.0), area.x / area.y.max(1.0));
    if p > a {
        let w = a / p;
        Rect::from_min_max(pos2((1.0 - w) / 2.0, 0.0), pos2((1.0 + w) / 2.0, 1.0))
    } else {
        let h = p / a;
        let top = (1.0 - h) * focus;
        Rect::from_min_max(pos2(0.0, top), pos2(1.0, top + h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;

    #[test]
    fn cover_keeps_proportions() {
        let wide = cover(vec2(2000.0, 1000.0), vec2(100.0, 100.0), 0.5);
        assert!((wide.width() - 0.5).abs() < 1e-4 && (wide.min.x - 0.25).abs() < 1e-4);
        let tall = cover(vec2(1000.0, 2000.0), vec2(100.0, 100.0), 0.0);
        assert!((tall.height() - 0.5).abs() < 1e-4 && tall.min.y == 0.0);
    }

    #[test]
    fn glow_stays_dark() {
        let snow = dimmed(ColorImage::filled([4, 4], Color32::from_rgb(240, 245, 250)));
        assert!(snow.pixels()[0].g() < 30);
        let night = dimmed(ColorImage::filled([4, 4], Color32::from_rgb(10, 20, 40)));
        assert!(night.pixels()[0].b() > night.pixels()[0].r());
    }

    #[test]
    fn only_black_logos_turn_white() {
        let logo = |ink: Color32| {
            let mut image = ColorImage::filled([4, 4], ink);
            image.pixels_mut()[0] = Color32::TRANSPARENT;
            on_black(image).pixels()[5]
        };
        assert_eq!(logo(Color32::from_rgb(10, 10, 10)), Color32::WHITE);
        assert_eq!(logo(Color32::from_rgb(200, 20, 30)), Color32::from_rgb(200, 20, 30));
    }

    #[test]
    fn widths_round_up() {
        assert_eq!(width_step(300.0), 320);
        assert_eq!(width_step(340.0), 320);
        assert_eq!(width_step(400.0), 480);
        assert_eq!(width_step(9000.0), 3840);
    }
}
