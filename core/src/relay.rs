//! Makes films start at once. A player opens a new connection for every place in a file it wants to look at: the start,
//! the index at the end, the start again, then where the viewer left off. Over the internet each of those takes a few
//! trips to the server and back. This stands in between on this computer: it keeps its connections to the server open,
//! remembers what was read, reads ahead, and fetches the start and the end of a film while its page is still being read.
//!
//! It only ever hands out what the server sent. If the server cannot send parts of a file, the player is sent there.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use ureq::Agent;

use crate::jellyfin::Client;
use crate::jellyfin::playback::{Plan, PlanError, PlanRequest};

/// Files are fetched in pieces of this size, so that a connection is free for the next one soon after a jump.
const BLOCK: u64 = 2 << 20;
/// How far ahead of the player to read, in blocks: a few seconds of the heaviest films.
const AHEAD: u64 = 32;
/// How many blocks behind the player to remember, for small jumps back.
const BEHIND: u64 = 8;
/// Fetched at the same time, once the player reads on steadily.
const PARALLEL: usize = 3;
/// The index of a film is near its end.
const TAIL: u64 = 2 << 20;
/// A prepared answer from the server is good for this long.
const FRESH: Duration = Duration::from_secs(300);
/// Films to remember the start and end of.
const FILMS: usize = 4;
/// Waits between attempts to go on after the connection broke.
const RETRIES: [u64; 5] = [100, 400, 1000, 2000, 4000];

#[derive(Default)]
struct Piece {
    bytes: Vec<u8>,
    done: bool,
    failed: bool,
}

#[derive(Default)]
struct Block {
    piece: Mutex<Piece>,
    more: Condvar,
}

/// A player reading the file.
struct Reader {
    /// The block it is in, and how many it has read in a row.
    at: u64,
    steady: u64,
    /// It closed the connection a moment ago. What it read is kept, but nothing more is fetched for it.
    gone: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Size {
    Unknown,
    Known(u64),
    /// The server does not send parts of this file, or nothing at all.
    Refused,
}

struct Contents {
    size: Size,
    kind: Option<String>,
    blocks: HashMap<u64, Arc<Block>>,
    readers: HashMap<u64, Reader>,
    /// The start and the end, kept as long as the film is.
    kept: Vec<u64>,
}

struct Film {
    url: String,
    agent: Agent,
    contents: Mutex<Contents>,
    /// The size became known.
    sized: Condvar,
}

impl Film {
    fn new(url: &str, agent: Agent) -> Arc<Self> {
        let contents = Contents { size: Size::Unknown, kind: None, blocks: HashMap::new(), readers: HashMap::new(), kept: vec![0] };
        let film = Arc::new(Self { url: url.into(), agent, contents: Mutex::new(contents), sized: Condvar::new() });
        film.pump(&mut film.contents.lock().unwrap());
        film
    }

    /// Starts fetching what is wanted next.
    fn pump(self: &Arc<Self>, contents: &mut Contents) {
        let blocks = match contents.size {
            Size::Known(size) => size.div_ceil(BLOCK),
            Size::Unknown => 1,
            Size::Refused => return,
        };
        let mut start: Vec<u64> = contents.kept.iter().copied().filter(|b| !contents.blocks.contains_key(b)).collect();
        for reader in contents.readers.values().filter(|r| !r.gone) {
            // The block a player waits for gets the whole connection to itself.
            let together = if reader.steady < 2 { 1 } else { PARALLEL };
            let ahead = (reader.at..blocks.min(reader.at + AHEAD)).collect::<Vec<_>>();
            let busy = ahead.iter().filter(|b| contents.blocks.get(b).is_some_and(|b| !b.piece.lock().unwrap().done)).count();
            start.extend(ahead.into_iter().filter(|b| !contents.blocks.contains_key(b)).take(together.saturating_sub(busy)));
        }
        start.sort_unstable();
        start.dedup();
        for index in start {
            let block = Arc::new(Block::default());
            contents.blocks.insert(index, block.clone());
            let film = self.clone();
            std::thread::spawn(move || film.fetch(index, &block));
        }
        if !contents.readers.is_empty() {
            self.forget(contents);
        }
    }

    /// Drops what no player is near to.
    fn forget(&self, contents: &mut Contents) {
        let Contents { blocks, readers, kept, .. } = contents;
        blocks.retain(|b, _| kept.contains(b) || readers.values().any(|r| *b + BEHIND >= r.at && *b < r.at + AHEAD));
    }

    fn wanted(&self, index: u64, block: &Arc<Block>) -> bool {
        self.contents.lock().unwrap().blocks.get(&index).is_some_and(|b| Arc::ptr_eq(b, block))
    }

    fn fetch(self: Arc<Self>, index: u64, block: &Arc<Block>) {
        let mut attempts = RETRIES.iter();
        loop {
            match self.fetch_once(index, block) {
                Ok(()) => break,
                Err(reason) => {
                    let give_up = !self.wanted(index, block) || self.contents.lock().unwrap().size == Size::Refused;
                    match attempts.next().filter(|_| !give_up) {
                        Some(wait) => {
                            log::debug!("relay: block {index}: {reason}; trying again");
                            std::thread::sleep(Duration::from_millis(*wait));
                        }
                        None => {
                            if !give_up {
                                log::warn!("relay: block {index}: {reason}");
                            }
                            let mut contents = self.contents.lock().unwrap();
                            if contents.size == Size::Unknown {
                                contents.size = Size::Refused;
                                self.sized.notify_all();
                            }
                            // Or a later look at this place would find it broken.
                            if contents.blocks.get(&index).is_some_and(|b| Arc::ptr_eq(b, block)) {
                                contents.blocks.remove(&index);
                            }
                            let mut piece = block.piece.lock().unwrap();
                            (piece.done, piece.failed) = (true, true);
                            block.more.notify_all();
                            return;
                        }
                    }
                }
            }
        }
        self.pump(&mut self.contents.lock().unwrap());
    }

    fn fetch_once(self: &Arc<Self>, index: u64, block: &Arc<Block>) -> Result<(), String> {
        let have = block.piece.lock().unwrap().bytes.len() as u64;
        let (from, to) = (index * BLOCK + have, (index + 1) * BLOCK - 1);
        let mut response =
            self.agent.get(&self.url).header("Range", format!("bytes={from}-{to}")).header("Accept-Encoding", "identity").call().map_err(|e| e.to_string())?;
        let total = response.headers().get("content-range").and_then(|v| v.to_str().ok()).and_then(range_total);
        let (206, Some(total)) = (response.status().as_u16(), total) else {
            let mut contents = self.contents.lock().unwrap();
            if contents.size == Size::Unknown {
                contents.size = Size::Refused;
                self.sized.notify_all();
            }
            return Err("the server does not send parts".into());
        };
        {
            let mut contents = self.contents.lock().unwrap();
            if contents.size == Size::Unknown {
                contents.kind = response.headers().get("content-type").and_then(|v| v.to_str().ok()).map(str::to_owned);
                contents.size = Size::Known(total);
                let last = total.saturating_sub(1) / BLOCK;
                contents.kept.extend((total.saturating_sub(TAIL) / BLOCK).max(1)..=last);
                self.sized.notify_all();
                self.pump(&mut contents);
            }
        }
        let end = (to + 1).min(total);
        let mut reader = response.body_mut().as_reader();
        let mut buffer = vec![0; 64 << 10];
        loop {
            let read = reader.read(&mut buffer).map_err(|e| e.to_string())?;
            let mut piece = block.piece.lock().unwrap();
            if read > 0 {
                piece.bytes.extend_from_slice(&buffer[..read]);
                block.more.notify_all();
                drop(piece);
                // The player went elsewhere.
                if !self.wanted(index, block) {
                    return Err("no longer wanted".into());
                }
                continue;
            }
            if index * BLOCK + (piece.bytes.len() as u64) < end {
                return Err("the connection broke".into());
            }
            piece.done = true;
            block.more.notify_all();
            return Ok(());
        }
    }

    fn size(&self) -> Option<(u64, Option<String>)> {
        let contents = self.contents.lock().unwrap();
        let (contents, _) = self.sized.wait_timeout_while(contents, Duration::from_secs(40), |c| c.size == Size::Unknown).unwrap();
        match contents.size {
            Size::Known(size) => Some((size, contents.kind.clone())),
            _ => None,
        }
    }

    /// Hands out the bytes from `from` up to `to`, for as long as the player takes them.
    fn send(self: &Arc<Self>, reader: u64, stream: &mut TcpStream, from: u64, to: u64) -> std::io::Result<()> {
        let mut position = from;
        let first = from / BLOCK;
        while position < to {
            let index = position / BLOCK;
            let block = {
                let mut contents = self.contents.lock().unwrap();
                contents.readers.insert(reader, Reader { at: index, steady: index - first, gone: false });
                self.pump(&mut contents);
                match contents.blocks.get(&index) {
                    Some(block) => block.clone(),
                    None => {
                        // Another player on the same film keeps the connections busy; this one comes first.
                        let block = Arc::new(Block::default());
                        contents.blocks.insert(index, block.clone());
                        let (film, block2) = (self.clone(), block.clone());
                        std::thread::spawn(move || film.fetch(index, &block2));
                        block
                    }
                }
            };
            let end = ((index + 1) * BLOCK).min(to);
            while position < end {
                let offset = (position - index * BLOCK) as usize;
                let bytes = {
                    let piece = block.piece.lock().unwrap();
                    let (piece, _) = block.more.wait_timeout_while(piece, Duration::from_secs(60), |p| p.bytes.len() <= offset && !p.done).unwrap();
                    let until = piece.bytes.len().min((end - index * BLOCK) as usize).min(offset + (256 << 10));
                    if until <= offset {
                        return Err(std::io::Error::other(if piece.failed { "the server stopped sending" } else { "the server sent nothing" }));
                    }
                    piece.bytes[offset..until].to_vec()
                };
                stream.write_all(&bytes)?;
                position += bytes.len() as u64;
            }
        }
        Ok(())
    }
}

/// "bytes 0-99/1234" is about a file of 1234 bytes.
fn range_total(header: &str) -> Option<u64> {
    header.rsplit_once('/')?.1.trim().parse().ok()
}

/// What "bytes=100-", "bytes=100-199" and "bytes=-50" ask for, as first and one past the last.
fn asked(range: &str, size: u64) -> Option<(u64, u64)> {
    let (from, to) = range.trim().strip_prefix("bytes=")?.split_once('-')?;
    let (from, to) = match (from.trim(), to.trim()) {
        ("", last) => (size.saturating_sub(last.parse().ok()?), size),
        (from, "") => (from.parse().ok()?, size),
        (from, to) => (from.parse().ok()?, to.parse::<u64>().ok()?.saturating_add(1).min(size)),
    };
    (from < to).then_some((from, to))
}

/// The server's answer to how to play something, asked for ahead of time.
struct Prepared {
    request: PlanRequest,
    at: Instant,
    /// The person and server it was asked for.
    who: String,
    plan: Mutex<Option<Result<Plan, PlanError>>>,
    ready: Condvar,
}

struct Shared {
    port: u16,
    /// Only who knows this gets anything: other programs on this computer can reach the port too.
    key: String,
    agent: Agent,
    films: Mutex<Vec<(u64, Arc<Film>)>>,
    prepared: Mutex<Vec<Arc<Prepared>>>,
    counter: AtomicU64,
}

/// Cheap to clone.
#[derive(Clone)]
pub struct Relay(Option<Arc<Shared>>);

impl Default for Relay {
    fn default() -> Self {
        Self::start()
    }
}

impl Relay {
    pub fn start() -> Self {
        let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).and_then(|l| Ok((l.local_addr()?.port(), l))) {
            Ok(listener) => listener,
            Err(e) => {
                log::warn!("no relay, players go to the server themselves: {e}");
                return Self(None);
            }
        };
        let (port, listener) = listener;
        let random = || RandomState::new().hash_one(Instant::now());
        let shared = Arc::new(Shared {
            port,
            key: format!("{:016x}{:016x}", random(), random()),
            agent: crate::jellyfin::media_agent(),
            films: Mutex::default(),
            prepared: Mutex::default(),
            counter: AtomicU64::new(1),
        });
        let weak = Arc::downgrade(&shared);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Some(shared) = weak.upgrade() else { return };
                match stream {
                    Ok(stream) => {
                        std::thread::spawn(move || shared.serve(stream));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(50)),
                }
            }
        });
        Self(Some(shared))
    }

    /// Does what can be done before Play is pressed. Call it as often as you like.
    pub fn prepare(&self, client: &Client, request: PlanRequest) {
        let Some(shared) = &self.0 else { return };
        let prepared = Arc::new(Prepared { request, at: Instant::now(), who: client.who(), plan: Mutex::new(None), ready: Condvar::new() });
        {
            let mut all = shared.prepared.lock().unwrap();
            all.retain(|p| p.at.elapsed() < FRESH);
            if all.iter().any(|p| p.request == prepared.request && p.who == prepared.who) {
                return;
            }
            if all.len() >= FILMS {
                all.remove(0);
            }
            all.push(prepared.clone());
        }
        let (shared, client) = (shared.clone(), client.clone());
        std::thread::spawn(move || {
            let plan = client.plan(&prepared.request);
            if let Ok(plan) = &plan
                && !plan.converted
            {
                shared.film(&plan.url);
            }
            *prepared.plan.lock().unwrap() = Some(plan);
            prepared.ready.notify_all();
        });
    }

    /// Like `Client::plan`, from what was prepared if anything was.
    pub fn plan(&self, client: &Client, request: &PlanRequest) -> Result<Plan, PlanError> {
        let prepared = self.0.as_ref().and_then(|shared| {
            let mut all = shared.prepared.lock().unwrap();
            let at = all.iter().position(|p| p.request == *request && p.who == client.who() && p.at.elapsed() < FRESH)?;
            // Used once: the server counts every viewing on its own.
            Some(all.remove(at))
        });
        if let Some(prepared) = prepared {
            let plan = prepared.plan.lock().unwrap();
            let (mut plan, _) = prepared.ready.wait_timeout_while(plan, Duration::from_secs(20), |p| p.is_none()).unwrap();
            if let Some(Ok(plan)) = plan.take() {
                return Ok(plan);
            }
        }
        client.plan(request)
    }

    /// The address on this computer to play a file on the server from.
    pub fn address(&self, url: &str) -> String {
        match &self.0 {
            Some(shared) if url.starts_with("http") => format!("http://127.0.0.1:{}/{}/{}", shared.port, shared.key, shared.film(url)),
            _ => url.into(),
        }
    }
}

impl Shared {
    fn film(&self, url: &str) -> u64 {
        let mut films = self.films.lock().unwrap();
        if let Some(at) = films.iter().position(|(_, f)| f.url == url && f.contents.lock().unwrap().size != Size::Refused) {
            let film = films.remove(at);
            let id = film.0;
            films.push(film);
            return id;
        }
        if films.len() >= FILMS
            && let Some(at) = films.iter().position(|(_, f)| f.contents.lock().unwrap().readers.is_empty())
        {
            films.remove(at);
        }
        let id = self.counter.fetch_add(1, Ordering::Relaxed);
        films.push((id, Film::new(url, self.agent.clone())));
        id
    }

    fn serve(&self, mut stream: TcpStream) {
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
        let Ok(copy) = stream.try_clone() else { return };
        let mut lines = BufReader::new(copy.take(16 << 10)).lines();
        let Some(Ok(first)) = lines.next() else { return };
        let mut range = None;
        for line in lines.map_while(Result::ok).take_while(|l| !l.is_empty()) {
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("range")
            {
                range = Some(value.trim().to_owned());
            }
        }
        let mut words = first.split(' ');
        let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
        let id = path.strip_prefix('/').and_then(|p| p.split_once('/')).filter(|(key, _)| *key == self.key).and_then(|(_, id)| id.parse::<u64>().ok());
        let film = id.and_then(|id| self.films.lock().unwrap().iter().find(|(i, _)| *i == id).map(|(_, f)| f.clone()));
        let Some(film) = film.filter(|_| matches!(method, "GET" | "HEAD")) else {
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            return;
        };
        let Some((size, kind)) = film.size() else {
            let _ = write!(stream, "HTTP/1.1 302 Found\r\nLocation: {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", film.url);
            return;
        };
        let (from, to, status) = match range.as_deref().map(|r| asked(r, size)) {
            None => (0, size, "200 OK"),
            Some(Some((from, to))) => (from, to, "206 Partial Content"),
            Some(None) => {
                let _ = write!(stream, "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{size}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                return;
            }
        };
        let mut head = format!("HTTP/1.1 {status}\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n", to - from);
        if let Some(kind) = kind {
            head += &format!("Content-Type: {kind}\r\n");
        }
        if range.is_some() {
            head += &format!("Content-Range: bytes {from}-{}/{size}\r\n", to.saturating_sub(1));
        }
        if stream.write_all((head + "\r\n").as_bytes()).is_err() || method == "HEAD" {
            return;
        }
        let reader = self.counter.fetch_add(1, Ordering::Relaxed);
        if let Err(e) = film.send(reader, &mut stream, from, to) {
            log::debug!("relay: {e}");
        }
        drop(stream);
        if let Some(reader) = film.contents.lock().unwrap().readers.get_mut(&reader) {
            reader.gone = true;
        }
        // Players look around at the start; what they skipped over is wanted again right after.
        std::thread::sleep(Duration::from_secs(2));
        let mut contents = film.contents.lock().unwrap();
        contents.readers.remove(&reader);
        film.forget(&mut contents);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(asked("bytes=0-", 100), Some((0, 100)));
        assert_eq!(asked("bytes=10-19", 100), Some((10, 20)));
        assert_eq!(asked("bytes=90-500", 100), Some((90, 100)));
        assert_eq!(asked("bytes=-10", 100), Some((90, 100)));
        assert_eq!(asked("bytes=100-", 100), None);
        assert_eq!(asked("bytes=18446744073709551615-", 100), None);
        assert_eq!(asked("bytes=0-18446744073709551615", 100), Some((0, 100)));
        assert_eq!(asked("lines=1-2", 100), None);
        assert_eq!(range_total("bytes 0-99/1234"), Some(1234));
        assert_eq!(range_total("bytes 0-99/*"), None);
    }

    fn byte(at: u64) -> u8 {
        (at.wrapping_mul(2654435761) >> 13) as u8
    }

    /// A server with one file of `size` bytes. It breaks the connection in the middle of an answer now and then.
    fn server(size: u64, parts: bool, breaks: bool) -> (String, Arc<AtomicU64>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let count = Arc::new(AtomicU64::new(0));
        let seen = count.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().map_while(Result::ok) {
                let seen = seen.clone();
                std::thread::spawn(move || {
                    let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                    loop {
                        let head: Vec<String> = lines.by_ref().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
                        if head.is_empty() {
                            return;
                        }
                        let n = seen.fetch_add(1, Ordering::Relaxed);
                        let range = head.iter().find_map(|l| l.to_lowercase().strip_prefix("range:").and_then(|r| asked(r, size)));
                        let (from, to) = range.filter(|_| parts).unwrap_or((0, size));
                        let status = if parts { "206 Partial Content" } else { "200 OK" };
                        let span = if parts { format!("Content-Range: bytes {from}-{}/{size}\r\n", to - 1) } else { String::new() };
                        write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{span}\r\n", to - from).unwrap();
                        let mut body: Vec<u8> = (from..to).map(byte).collect();
                        let broken = breaks && n % 3 == 1;
                        if broken {
                            body.truncate(body.len() / 2);
                        }
                        if stream.write_all(&body).is_err() || broken {
                            let _ = stream.shutdown(std::net::Shutdown::Both);
                            return;
                        }
                    }
                });
            }
        });
        (format!("http://127.0.0.1:{port}/film"), count)
    }

    fn read(address: &str, from: u64, to: u64) -> Vec<u8> {
        let agent = crate::jellyfin::media_agent();
        let mut response = agent.get(address).header("Range", format!("bytes={from}-{}", to - 1)).call().unwrap();
        response.body_mut().with_config().limit(1 << 30).read_to_vec().unwrap()
    }

    #[test]
    fn hands_out_the_same_bytes_even_when_the_connection_breaks() {
        let size = BLOCK * 7 + 12345;
        let (url, _) = server(size, true, true);
        let relay = Relay::start();
        let address = relay.address(&url);
        for (from, to) in [(0, size), (size - 100, size), (BLOCK - 5, BLOCK * 2 + 5), (BLOCK * 6 + 1, size), (3, 4)] {
            let bytes = read(&address, from, to);
            assert_eq!(bytes.len() as u64, to - from);
            assert!(bytes.iter().zip(from..).all(|(b, at)| *b == byte(at)), "wrong bytes in {from}-{to}");
        }
    }

    #[test]
    fn the_start_and_the_end_are_fetched_only_once() {
        let size = BLOCK * 50;
        let (url, count) = server(size, true, false);
        let relay = Relay::start();
        let address = relay.address(&url);
        assert_eq!(read(&address, size - 1000, size).len(), 1000);
        assert_eq!(read(&address, 0, 1000).len(), 1000);
        std::thread::sleep(Duration::from_millis(200));
        let before = count.load(Ordering::Relaxed);
        assert_eq!(read(&address, size - 5000, size).len(), 5000);
        assert_eq!(count.load(Ordering::Relaxed), before);
    }

    #[test]
    fn a_server_that_sends_no_parts_is_left_to_the_player() {
        let (url, _) = server(5000, false, false);
        let relay = Relay::start();
        let address = relay.address(&url);
        let agent = Agent::config_builder().max_redirects(0).max_redirects_will_error(false).build().new_agent();
        let response = agent.get(&address).call().unwrap();
        assert_eq!(response.status().as_u16(), 302);
        assert_eq!(response.headers().get("location").unwrap().to_str().unwrap(), url);
    }

    #[test]
    fn strangers_get_nothing() {
        let (url, _) = server(5000, true, false);
        let relay = Relay::start();
        let address = relay.address(&url);
        let (start, id) = address.rsplit_once('/').unwrap();
        let guess = format!("{}{}/{id}", &start[..start.len() - 4], if start.ends_with("0000") { "1111" } else { "0000" });
        assert!(matches!(crate::jellyfin::media_agent().get(&guess).call(), Err(ureq::Error::StatusCode(404))));
    }
}
