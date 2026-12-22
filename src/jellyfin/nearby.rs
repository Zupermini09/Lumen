//! Asks the home network for Jellyfin servers, so that nobody has to type an address.

use std::net::{Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant};

use serde::Deserialize;

const PORT: u16 = 7359;
const PATIENCE: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Nearby {
    #[serde(default)]
    id: String,
    pub name: String,
    pub address: String,
}

/// Anyone in the network can answer, so take nothing that is not plainly a server.
fn read(answer: &[u8]) -> Option<Nearby> {
    let mut server: Nearby = serde_json::from_slice(answer).ok()?;
    let web = server.address.starts_with("http://") || server.address.starts_with("https://");
    server.name = server.name.trim().chars().filter(|c| !c.is_control()).take(60).collect();
    (web && server.address.len() < 200 && !server.name.is_empty()).then_some(server)
}

pub fn nearby() -> Vec<Nearby> {
    let mut found: Vec<Nearby> = Vec::new();
    let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else { return found };
    let _ = socket.set_broadcast(true);
    for target in [Ipv4Addr::BROADCAST, Ipv4Addr::LOCALHOST] {
        if let Err(e) = socket.send_to(b"Who is JellyfinServer?", (target, PORT)) {
            log::info!("could not ask {target} for servers: {e}");
        }
    }
    let start = Instant::now();
    let mut answer = [0; 2048];
    while let Some(left) = PATIENCE.checked_sub(start.elapsed()).filter(|l| !l.is_zero()) {
        if socket.set_read_timeout(Some(left)).is_err() {
            break;
        }
        // Errors end only the wait for this answer: Windows reports closed ports here.
        if let Ok((size, _)) = socket.recv_from(&mut answer)
            && let Some(server) = read(&answer[..size])
            && !found.iter().any(|f| f.address == server.address || (!f.id.is_empty() && f.id == server.id))
            && found.len() < 4
        {
            found.push(server);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn believes_only_servers() {
        let good = read(br#"{"Address":"http://192.168.1.5:8096","Id":"a","Name":" Living\u0007 room ","EndpointAddress":null}"#).unwrap();
        assert_eq!((good.name.as_str(), good.address.as_str()), ("Living room", "http://192.168.1.5:8096"));
        assert!(read(br#"{"Address":"file:///etc/passwd","Id":"a","Name":"x"}"#).is_none());
        assert!(read(br#"{"Address":"http://a","Id":"a","Name":" "}"#).is_none());
        assert!(read(b"hello").is_none());
    }
}
