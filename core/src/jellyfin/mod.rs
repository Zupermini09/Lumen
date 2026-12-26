//! Talks to a Jellyfin server.

pub mod models;
pub mod nearby;
pub mod playback;

use std::fmt;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig};

pub use models::*;

/// What went wrong, in words for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApiError {
    NotFound(String),
    Refused(String),
    Timeout(String),
    Certificate(String),
    Unreachable(String),
    NotJellyfin(String),
    WrongPassword,
    /// The session is no longer valid.
    SignedOut,
    Forbidden,
    Missing,
    Server(u16),
    BadAnswer(String),
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(host) => write!(f, "There is no server called \"{host}\". Check the address for typing mistakes, and that you are online."),
            Self::Refused(host) => write!(f, "{host} is there, but Jellyfin is not answering. Check that the server is running and that the port is right."),
            Self::Timeout(host) => write!(f, "{host} took too long to answer. The server may be busy or switched off."),
            Self::Certificate(host) => write!(f, "The secure connection to {host} could not be trusted: its certificate is not valid. If this is a server at home, try http:// instead of https://."),
            Self::Unreachable(host) => write!(f, "Lumen could not reach {host}. Check your internet connection and that the server is running."),
            Self::NotJellyfin(host) => write!(f, "{host} answered, but it is not a Jellyfin server."),
            Self::WrongPassword => write!(f, "That user name or password is not right."),
            Self::SignedOut => write!(f, "You have been signed out. Please sign in again."),
            Self::Forbidden => write!(f, "Your account is not allowed to do this. Ask the person who runs the server."),
            Self::Missing => write!(f, "The server no longer has this. It may have been removed."),
            Self::Server(code) => write!(f, "The server ran into a problem (error {code}). Try again in a moment."),
            Self::BadAnswer(_) => write!(f, "The server sent an answer Lumen does not understand. It may need an update."),
        }
    }
}

pub type Result<T> = std::result::Result<T, ApiError>;

fn describe(error: ureq::Error, host: &str) -> ApiError {
    let host = host.to_string();
    let text = error.to_string().to_lowercase();
    match error {
        ureq::Error::StatusCode(401) => ApiError::SignedOut,
        ureq::Error::StatusCode(403) => ApiError::Forbidden,
        ureq::Error::StatusCode(404) => ApiError::Missing,
        ureq::Error::StatusCode(code) => ApiError::Server(code),
        ureq::Error::Timeout(_) => ApiError::Timeout(host),
        ureq::Error::HostNotFound => ApiError::NotFound(host),
        ureq::Error::Json(e) => ApiError::BadAnswer(e.to_string()),
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => ApiError::Refused(host),
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::TimedOut => ApiError::Timeout(host),
        _ if text.contains("certificate") => ApiError::Certificate(host),
        _ if text.contains("lookup") || text.contains("resolve") || text.contains("not known") => ApiError::NotFound(host),
        _ => {
            log::warn!("request to {host} failed: {text}");
            ApiError::Unreachable(host)
        }
    }
}

pub fn agent() -> Agent {
    Agent::config_builder()
        .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(45)))
        .user_agent(concat!("Lumen/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// For films: keeps more connections open, for longer.
pub fn media_agent() -> Agent {
    Agent::config_builder()
        .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        // Films come in small pieces, and what arrived of one is kept.
        .timeout_recv_body(Some(Duration::from_secs(20)))
        .max_idle_connections_per_host(6)
        .max_idle_age(Duration::from_secs(60))
        .user_agent(concat!("Lumen/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Sort {
    #[default]
    Name,
    Added,
    Released,
    Rating,
    Length,
}

impl Sort {
    pub const ALL: [Sort; 5] = [Sort::Name, Sort::Added, Sort::Released, Sort::Rating, Sort::Length];

    pub fn label(self) -> &'static str {
        match self {
            Sort::Name => "Name",
            Sort::Added => "Recently added",
            Sort::Released => "Release date",
            Sort::Rating => "Rating",
            Sort::Length => "Length",
        }
    }

    /// Names from A, everything else from the newest, best or longest; `reverse` turns that around.
    fn query(self, reverse: bool) -> String {
        let (by, ascending) = match self {
            Sort::Name => ("SortName", true),
            Sort::Added => ("DateCreated,SortName", false),
            Sort::Released => ("PremiereDate,ProductionYear,SortName", false),
            Sort::Rating => ("CommunityRating,SortName", false),
            Sort::Length => ("Runtime,SortName", false),
        };
        format!("{by}&sortOrder={}", if ascending != reverse { "Ascending" } else { "Descending" })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub sort: Sort,
    pub reverse: bool,
    pub unwatched: bool,
    pub only_4k: bool,
    pub genre: Option<String>,
    /// The first year of ten.
    pub decade: Option<i32>,
}

const LIST_FIELDS: &str = "fields=Overview,Genres,ChildCount&enableImageTypes=Primary,Thumb,Backdrop,Logo&imageTypeLimit=1";

/// A connection to one server, signed in once `token` is set. Cheap to clone.
#[derive(Clone)]
pub struct Client {
    agent: Agent,
    pub address: String,
    pub device_id: String,
    /// As the server lists it among the signed-in devices.
    device: String,
    pub user_id: String,
    token: String,
}

impl Client {
    pub fn new(address: &str, device_id: &str) -> Self {
        Self { agent: agent(), address: address.trim_end_matches('/').into(), device_id: device_id.into(), device: std::env::consts::OS.into(), user_id: String::new(), token: String::new() }
    }

    pub fn signed_in(mut self, user_id: &str, token: &str) -> Self {
        self.user_id = user_id.into();
        self.token = token.into();
        self
    }

    /// Headers take no quotes and nothing beyond plain letters.
    pub fn on_device(mut self, name: &str) -> Self {
        let name: String = name.chars().filter(|c| (c.is_ascii_graphic() || *c == ' ') && !matches!(c, '"' | '\\' | ',')).take(60).collect();
        if !name.trim().is_empty() {
            self.device = name.trim().into();
        }
        self
    }

    /// Tells one person on one server from another.
    pub(crate) fn who(&self) -> String {
        format!("{} {} {}", self.address, self.user_id, self.token)
    }

    pub fn host(&self) -> &str {
        self.address.split("://").last().unwrap_or(&self.address)
    }

    fn authorization(&self) -> String {
        let mut header = format!(
            "MediaBrowser Client=\"Lumen\", Device=\"{}\", DeviceId=\"{}\", Version=\"{}\"",
            self.device,
            self.device_id,
            env!("CARGO_PKG_VERSION")
        );
        if !self.token.is_empty() {
            header += &format!(", Token=\"{}\"", self.token);
        }
        header
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let request = self.agent.get(format!("{}/{path}", self.address)).header("Authorization", self.authorization());
        let mut response = request.call().map_err(|e| describe(e, self.host()))?;
        response.body_mut().with_config().limit(64 << 20).read_json().map_err(|e| describe(e, self.host()))
    }

    fn post<T: DeserializeOwned>(&self, path: &str, body: &Value) -> Result<T> {
        let request = self.agent.post(format!("{}/{path}", self.address)).header("Authorization", self.authorization());
        let mut response = request.send_json(body).map_err(|e| describe(e, self.host()))?;
        response.body_mut().read_json().map_err(|e| describe(e, self.host()))
    }

    /// For calls whose answer does not matter.
    fn send(&self, method: &str, path: &str, body: &Value) -> Result<()> {
        let url = format!("{}/{path}", self.address);
        let auth = self.authorization();
        let sent = if method == "DELETE" {
            self.agent.delete(url).header("Authorization", auth).call()
        } else {
            self.agent.post(url).header("Authorization", auth).send_json(body)
        };
        sent.map(|_| ()).map_err(|e| describe(e, self.host()))
    }

    // ---- Accounts ----

    pub fn public_info(&self) -> Result<PublicInfo> {
        let info: PublicInfo = self.get("System/Info/Public").map_err(|e| match e {
            ApiError::Missing | ApiError::BadAnswer(_) | ApiError::Forbidden | ApiError::SignedOut => ApiError::NotJellyfin(self.host().into()),
            other => other,
        })?;
        if info.id.is_none() || info.version.is_none() {
            return Err(ApiError::NotJellyfin(self.host().into()));
        }
        Ok(info)
    }

    pub fn public_users(&self) -> Result<Vec<User>> {
        self.get("Users/Public")
    }

    pub fn sign_in(&self, name: &str, password: &str) -> Result<AuthResult> {
        self.post("Users/AuthenticateByName", &json!({ "Username": name, "Pw": password })).map_err(|e| match e {
            ApiError::SignedOut | ApiError::Forbidden => ApiError::WrongPassword,
            other => other,
        })
    }

    /// Whether signing in with a code from another device is switched on. Servers that do not say get the benefit of the doubt.
    pub fn quick_connect_enabled(&self) -> bool {
        self.get("QuickConnect/Enabled").unwrap_or(true)
    }

    pub fn quick_connect_start(&self) -> Result<QuickConnect> {
        self.post("QuickConnect/Initiate", &json!({}))
    }

    pub fn quick_connect_approved(&self, secret: &str) -> Result<bool> {
        self.get::<QuickConnect>(&format!("QuickConnect/Connect?secret={}", encode(secret))).map(|q| q.authenticated)
    }

    pub fn quick_connect_finish(&self, secret: &str) -> Result<AuthResult> {
        self.post("Users/AuthenticateWithQuickConnect", &json!({ "Secret": secret }))
    }

    pub fn me(&self) -> Result<User> {
        self.get(&format!("Users/{}", self.user_id))
    }

    pub fn sign_out(&self) -> Result<()> {
        self.send("POST", "Sessions/Logout", &json!({}))
    }

    // ---- Browsing ----

    fn list(&self, path: &str) -> Result<Vec<Item>> {
        self.get::<ItemList>(path).map(|l| l.items)
    }

    pub fn libraries(&self) -> Result<Vec<Item>> {
        self.list(&format!("UserViews?userId={}", self.user_id))
    }

    pub fn continue_watching(&self) -> Result<Vec<Item>> {
        self.list(&format!("UserItems/Resume?userId={}&limit=16&mediaTypes=Video&{LIST_FIELDS}", self.user_id))
    }

    pub fn next_up(&self) -> Result<Vec<Item>> {
        self.list(&format!("Shows/NextUp?userId={}&limit=20&enableResumable=false&{LIST_FIELDS}", self.user_id))
    }

    pub fn latest(&self, library: &str) -> Result<Vec<Item>> {
        self.get(&format!("Items/Latest?userId={}&parentId={library}&limit=20&{LIST_FIELDS}", self.user_id))
    }

    /// Candidates for the big picture on the home page.
    pub fn featured(&self) -> Result<Vec<Item>> {
        self.list(&format!(
            "Items?userId={}&recursive=true&includeItemTypes=Movie,Series&filters=IsUnplayed&imageTypes=Backdrop&sortBy=Random&limit=6&{LIST_FIELDS}",
            self.user_id
        ))
    }

    /// One page of what a library, collection or folder holds.
    pub fn children(&self, parent: &Item, filter: &Filter, start: usize, limit: usize) -> Result<ItemList> {
        self.get(&format!("{}&startIndex={start}&limit={limit}&{LIST_FIELDS}", self.children_query(parent, filter)))
    }

    /// How many come before the first name with this letter.
    pub fn index_of(&self, parent: &Item, filter: &Filter, letter: char) -> Result<usize> {
        let list: ItemList = self.get(&format!("{}&nameLessThan={letter}&limit=0", self.children_query(parent, filter)))?;
        Ok(list.total_record_count)
    }

    /// One of them, by chance.
    pub fn any_child(&self, parent: &Item, filter: &Filter) -> Result<Option<Item>> {
        let total = self.get::<ItemList>(&format!("{}&limit=0", self.children_query(parent, filter)))?.total_record_count;
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.subsec_nanos() as usize / 1000);
        Ok(self.children(parent, filter, seed % total.max(1), 1)?.items.into_iter().next())
    }

    fn children_query(&self, parent: &Item, filter: &Filter) -> String {
        let sort = filter.sort.query(filter.reverse);
        if parent.is("Genre") {
            return format!("Items?userId={}&recursive=true&includeItemTypes=Movie,Series&genres={}&sortBy={sort}", self.user_id, encode(&parent.name));
        }
        let mut query = format!("Items?userId={}&parentId={}", self.user_id, parent.id);
        match library_kinds(parent) {
            Some(kinds) => query += &format!("&recursive=true&includeItemTypes={kinds}&sortBy={sort}"),
            None if parent.is("MusicAlbum") => query += "&sortBy=ParentIndexNumber,IndexNumber,SortName",
            None => query += &format!("&sortBy={sort}"),
        }
        if filter.only_4k {
            query += "&is4K=true";
        }
        if let Some(decade) = filter.decade {
            let years: Vec<String> = (decade..decade + 10).map(|y| y.to_string()).collect();
            query += &format!("&years={}", years.join(","));
        }
        if filter.unwatched {
            query += "&filters=IsUnplayed";
        }
        if let Some(genre) = &filter.genre {
            query += &format!("&genres={}", encode(genre));
        }
        query
    }

    /// The genres of all movies and shows.
    pub fn all_genres(&self) -> Result<Vec<String>> {
        Ok(self.list(&format!("Genres?userId={}&sortBy=SortName&includeItemTypes=Movie,Series", self.user_id))?.into_iter().map(|g| g.name).collect())
    }

    pub fn genres(&self, library: &Item) -> Result<Vec<String>> {
        let kinds = library_kinds(library).map(|k| format!("&includeItemTypes={k}")).unwrap_or_default();
        Ok(self.list(&format!("Genres?userId={}&parentId={}&sortBy=SortName{kinds}", self.user_id, library.id))?.into_iter().map(|g| g.name).collect())
    }

    pub fn search(&self, term: &str, kinds: &str, limit: usize) -> Result<Vec<Item>> {
        self.list(&format!("Items?userId={}&searchTerm={}&recursive=true&includeItemTypes={kinds}&limit={limit}&{LIST_FIELDS}", self.user_id, encode(term)))
    }

    pub fn search_people(&self, term: &str) -> Result<Vec<Item>> {
        self.list(&format!("Persons?userId={}&searchTerm={}&limit=12&enableImageTypes=Primary", self.user_id, encode(term)))
    }

    pub fn favorites(&self, kinds: &str) -> Result<Vec<Item>> {
        self.list(&format!(
            "Items?userId={}&filters=IsFavorite&recursive=true&includeItemTypes={kinds}&sortBy=SortName&limit=200&{LIST_FIELDS}",
            self.user_id
        ))
    }

    pub fn person_items(&self, person: &str) -> Result<Vec<Item>> {
        self.list(&format!(
            "Items?userId={}&personIds={person}&recursive=true&includeItemTypes=Movie,Series&sortBy=PremiereDate&sortOrder=Descending&limit=100&{LIST_FIELDS}",
            self.user_id
        ))
    }

    pub fn item(&self, id: &str) -> Result<Item> {
        self.get(&format!("Items/{id}?userId={}", self.user_id))
    }

    pub fn similar(&self, id: &str) -> Result<Vec<Item>> {
        self.list(&format!("Items/{id}/Similar?userId={}&limit=16&{LIST_FIELDS}", self.user_id))
    }

    pub fn seasons(&self, series: &str) -> Result<Vec<Item>> {
        self.list(&format!("Shows/{series}/Seasons?userId={}&{LIST_FIELDS}", self.user_id))
    }

    pub fn episodes(&self, series: &str, season: &str) -> Result<Vec<Item>> {
        self.list(&format!("Shows/{series}/Episodes?userId={}&seasonId={season}&{LIST_FIELDS}", self.user_id))
    }

    /// The episode to continue a show with; the first one when nothing has been watched.
    pub fn series_next(&self, series: &str) -> Result<Option<Item>> {
        Ok(self.list(&format!("Shows/NextUp?userId={}&seriesId={series}&limit=1&{LIST_FIELDS}", self.user_id))?.into_iter().next())
    }

    pub fn first_episode(&self, series: &str, season: Option<&str>) -> Result<Option<Item>> {
        let season = season.map(|s| format!("&seasonId={s}")).unwrap_or_default();
        let list = self.list(&format!("Shows/{series}/Episodes?userId={}{season}&{LIST_FIELDS}", self.user_id))?;
        // Specials come first in the list, but nobody means those.
        let regular = |i: &&Item| i.parent_index_number != Some(0);
        let first = list.iter().filter(regular).find(|i| !i.user_data.played).or_else(|| list.iter().find(regular)).or(list.first()).cloned();
        Ok(first)
    }

    pub fn episode_after(&self, episode: &Item) -> Result<Option<Item>> {
        let Some(series) = &episode.series_id else { return Ok(None) };
        let list = self.list(&format!("Shows/{series}/Episodes?userId={}&startItemId={}&limit=2&{LIST_FIELDS}", self.user_id, episode.id))?;
        Ok(list.into_iter().find(|i| i.id != episode.id))
    }

    pub fn set_played(&self, id: &str, played: bool) -> Result<()> {
        self.send(if played { "POST" } else { "DELETE" }, &format!("UserPlayedItems/{id}?userId={}", self.user_id), &json!({}))
    }

    pub fn set_favorite(&self, id: &str, favorite: bool) -> Result<()> {
        self.send(if favorite { "POST" } else { "DELETE" }, &format!("UserFavoriteItems/{id}?userId={}", self.user_id), &json!({}))
    }

    // ---- Pictures ----

    pub fn image_url(&self, image: &ImageRef, width: u32) -> String {
        // Logos need their transparency, photos are smaller and faster as JPEG.
        let format = if image.kind == "Logo" { "Png" } else { "Jpg" };
        let index = if image.kind == "Backdrop" { "/0" } else { "" };
        format!("{}/Items/{}/Images/{}{index}?maxWidth={width}&quality=88&format={format}&tag={}", self.address, image.item, image.kind, encode(&image.tag))
    }

    /// A sheet of small pictures from a film, for previews while seeking.
    pub fn trickplay_url(&self, item: &str, source: &str, width: u32, sheet: usize) -> String {
        format!("{}/Videos/{item}/Trickplay/{width}/{sheet}.jpg?mediaSourceId={source}&ApiKey={}", self.address, encode(&self.token))
    }

    pub fn avatar_url(&self, user: &str, tag: &str) -> String {
        format!("{}/Users/{user}/Images/Primary?maxWidth=256&quality=90&tag={}", self.address, encode(tag))
    }
}

/// Libraries list what they are about, no matter how the files are sorted into folders.
fn library_kinds(parent: &Item) -> Option<&'static str> {
    if !matches!(parent.kind.as_str(), "CollectionFolder" | "UserView") {
        return None;
    }
    match parent.collection_type.as_deref() {
        Some("movies") => Some("Movie"),
        Some("tvshows") => Some("Series"),
        Some("music") => Some("MusicAlbum"),
        Some("musicvideos") => Some("MusicVideo"),
        Some("boxsets") => Some("BoxSet"),
        _ => None,
    }
}

pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out += &format!("%{byte:02X}");
        }
    }
    out
}

/// The addresses worth trying for what the user typed.
pub fn address_candidates(input: &str) -> Vec<String> {
    let input = input.trim().trim_end_matches('/').trim_end_matches("/web/index.html").trim_end_matches("/web");
    if input.is_empty() {
        return Vec::new();
    }
    let lower = input.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return vec![input.into()];
    }
    let (host, path) = input.split_once('/').map_or((input, String::new()), |(h, p)| (h, format!("/{p}")));
    let has_port = host.rsplit_once(':').is_some_and(|(_, p)| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    let mut list = vec![format!("https://{host}{path}"), format!("http://{host}{path}")];
    if !has_port {
        list.insert(1, format!("http://{host}:8096{path}"));
    }
    // An address in a home network: https is unlikely, and waiting for it takes long.
    let name = host.split(':').next().unwrap_or(host);
    if name == "localhost" || name.bytes().all(|b| b.is_ascii_digit() || b == b'.') || !name.contains('.') || name.ends_with(".local") {
        list.sort_by_key(|a| (a.starts_with("https"), !a.contains(":8096")));
    }
    list
}

/// Finds the server for what the user typed. The first failure is the most telling one.
pub fn find_server(input: &str, device_id: &str) -> Result<(Client, PublicInfo)> {
    let mut first = None;
    for address in address_candidates(input) {
        let client = Client::new(&address, device_id);
        match client.public_info() {
            Ok(info) => return Ok((client, info)),
            Err(e) => {
                log::info!("no server at {address}: {e:?}");
                first.get_or_insert(e);
            }
        }
    }
    Err(first.unwrap_or_else(|| ApiError::NotFound(input.trim().into())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_addresses() {
        assert_eq!(address_candidates("https://a.b/jellyfin/"), ["https://a.b/jellyfin"]);
        assert_eq!(address_candidates("media.example.com"), ["https://media.example.com", "http://media.example.com:8096", "http://media.example.com"]);
        assert_eq!(address_candidates("192.168.1.5"), ["http://192.168.1.5:8096", "http://192.168.1.5", "https://192.168.1.5"]);
        assert_eq!(address_candidates("nas:8096")[0], "http://nas:8096");
        assert_eq!(address_candidates("https://a.b/web/index.html"), ["https://a.b"]);
        assert!(address_candidates("  ").is_empty());
    }

    #[test]
    fn device_names_fit_in_a_header() {
        let header = |name| Client::new("http://a", "id").on_device(name).authorization();
        assert!(header("Mini\"s Pixel, \n9").contains("Device=\"Minis Pixel 9\", DeviceId=\"id\""));
        assert!(header("リビング").contains(&format!("Device=\"{}\"", std::env::consts::OS)));
    }

    #[test]
    fn encodes_queries() {
        assert_eq!(encode("Flåklypa & co"), "Fl%C3%A5klypa%20%26%20co");
    }
}
