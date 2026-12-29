//! The only place that talks to the internet. Nothing identifies the user:
//! requests carry the program's name and no cookies.

use std::collections::HashMap;
use std::io::Read;
use std::sync::{LazyLock, Mutex, RwLock};
use std::time::{Duration, Instant};
use ureq::http::header::{CONTENT_TYPE, REFERER};
use ureq::Agent;

/// Far above real pages; stops a broken server from filling the memory.
const MAX_BYTES: u64 = 64 << 20;
/// Shortest time between two requests to one server.
const PAUSE: Duration = Duration::from_millis(150);

/// Longer pauses between requests that some sites ask for, by host.
static PAUSES: LazyLock<RwLock<HashMap<String, Duration>>> = LazyLock::new(RwLock::default);

/// Keys to servers of the user's own, by the address of the server.
/// The second is what a server gave for the key, to be used in its place.
static KEYS: LazyLock<RwLock<HashMap<String, (String, Option<String>)>>> = LazyLock::new(RwLock::default);
/// Stands in an address for the key, so that keys are not kept in titles.
pub const KEY: &str = "{key}";

/// Sends this key, or `name:password`, with every request to the server at
/// `home`, and to no other.
pub fn set_key(home: &str, key: Option<&str>) {
    let mut keys = KEYS.write().unwrap();
    match key {
        Some(k) => keys.insert(home.to_string(), (k.to_string(), None)),
        None => keys.remove(home),
    };
}

pub fn set_token(home: &str, token: &str) {
    if let Some(k) = KEYS.write().unwrap().get_mut(home) {
        k.1 = Some(token.to_string());
    }
}

/// The key for the server an address is on.
fn key_for(url: &str) -> Option<(String, Option<String>)> {
    let keys = KEYS.read().unwrap();
    keys.iter().find(|(home, _)| url.strip_prefix(home.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('/'))).map(|k| k.1.clone())
}

fn base64(data: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for part in data.chunks(3) {
        let bits = part.iter().chain([0, 0].iter()).take(3).fold(0, |n, b| n << 8 | *b as usize);
        for i in 0..4 {
            out.push(if i > part.len() { '=' } else { LETTERS[bits >> (18 - 6 * i) & 63] as char });
        }
    }
    out
}

/// Spaces requests to a host further apart than usual.
pub fn set_pause(host: &str, pause: Duration) {
    PAUSES.write().unwrap().insert(host.to_string(), pause);
}

/// What to send along with a request.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Send<'a> {
    Nothing,
    Form(&'a str),
    Json(&'a str),
    /// Asks as `Nothing` does, with this header as well.
    With(&'a str, &'a str),
}

/// What a missing page (404) is reported as.
pub const GONE: &str = "The site no longer has this";
/// What a request without the right key (401) is reported as.
pub const LOCKED: &str = "The server does not accept this key";

pub trait Web: std::marker::Send + Sync {
    /// Fetches an address. `referer` may be empty; gives up when `stale` says so.
    fn fetch(&self, url: &str, body: Send, referer: &str, stale: &dyn Fn() -> bool) -> Result<Vec<u8>, String>;

    fn text(&self, url: &str, body: Send) -> Result<String, String> {
        self.fetch(url, body, "", &|| false).map(|b| String::from_utf8_lossy(&b).into_owned())
    }
}

pub struct Internet {
    agent: Agent,
    /// When each server may be asked again.
    next: Mutex<HashMap<String, Instant>>,
}

impl Internet {
    pub fn new() -> Internet {
        let agent = Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            // Enough for a large page on a very slow connection.
            .timeout_recv_body(Some(Duration::from_secs(300)))
            .http_status_as_error(false)
            .user_agent(concat!("RustManga/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Internet { agent, next: Mutex::default() }
    }

    /// Spreads requests out, so that no server is flooded.
    fn wait_turn(&self, url: &str) {
        let at = {
            let mut next = self.next.lock().unwrap();
            let slot = next.entry(host(url).to_string()).or_insert_with(Instant::now);
            let at = (*slot).max(Instant::now());
            // As slow as the site's Mihon extension asks for.
            let pause = PAUSES.read().unwrap().get(host(url)).copied().unwrap_or(PAUSE);
            *slot = at + pause;
            at
        };
        std::thread::sleep(at.saturating_duration_since(Instant::now()));
    }

    /// One attempt. The flag tells whether another one may help.
    fn once(&self, url: &str, body: Send, referer: &str, stale: &dyn Fn() -> bool) -> Result<Vec<u8>, (String, bool)> {
        let key = key_for(url);
        let filled = url.replace(&escape(KEY), &escape(key.as_ref().map_or("", |k| &k.0)));
        let url = filled.as_str();
        let login = key.map(|(key, token)| match token {
            Some(t) => ("Authorization", format!("Bearer {t}")),
            None if key.contains(':') => ("Authorization", format!("Basic {}", base64(key.as_bytes()))),
            None => ("X-API-Key", key),
        });
        let sent = match body {
            Send::Nothing | Send::With(..) => {
                let mut request = self.agent.get(url);
                if !referer.is_empty() {
                    request = request.header(REFERER, referer);
                }
                if let Send::With(name, value) = body {
                    request = request.header(name, value);
                }
                if let Some((name, value)) = &login {
                    request = request.header(*name, value);
                }
                request.call()
            }
            Send::Form(b) => self.agent.post(url).header(CONTENT_TYPE, "application/x-www-form-urlencoded").send(b),
            Send::Json(b) => {
                let mut request = self.agent.post(url).header(CONTENT_TYPE, "application/json");
                if let Some((name, value)) = &login {
                    request = request.header(*name, value);
                }
                request.send(b)
            }
        };
        let mut reply = sent.map_err(|e| (explain(&e), true))?;
        match reply.status().as_u16() {
            200..300 => {}
            401 => return Err((LOCKED.into(), false)),
            403 => return Err(("The site refused the request".into(), false)),
            404 | 410 => return Err((GONE.into(), false)),
            429 => return Err(("The site asks to slow down, try later".into(), true)),
            code => return Err((format!("The site answered with error {code}"), code >= 500)),
        }
        let mut reader = reply.body_mut().as_reader();
        let (mut out, mut part) = (Vec::new(), [0; 16 << 10]);
        loop {
            if stale() {
                return Err(("Cancelled".into(), false));
            }
            match reader.read(&mut part) {
                Ok(0) => return Ok(out),
                Ok(n) => out.extend(&part[..n]),
                Err(_) => return Err(("The connection was lost".into(), true)),
            }
            if out.len() as u64 > MAX_BYTES {
                return Err(("The file is too large".into(), false));
            }
        }
    }
}

impl Default for Internet {
    fn default() -> Internet {
        Internet::new()
    }
}

impl Web for Internet {
    fn fetch(&self, url: &str, body: Send, referer: &str, stale: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
        let url = &valid(url);
        let mut attempt = 0;
        loop {
            self.wait_turn(url);
            if stale() {
                return Err("Cancelled".into());
            }
            match self.once(url, body, referer, stale) {
                Err((_, true)) if attempt < 2 => attempt += 1,
                other => return other.map_err(|e| e.0),
            }
            std::thread::sleep(Duration::from_secs(attempt));
        }
    }
}

fn explain(e: &ureq::Error) -> String {
    match e {
        ureq::Error::HostNotFound => "No internet connection, or the site is gone".into(),
        ureq::Error::Timeout(_) => "The site does not answer".into(),
        ureq::Error::Io(_) | ureq::Error::ConnectionFailed => "Cannot connect to the site".into(),
        e => format!("Cannot connect: {e}"),
    }
}

/// Server part of an address.
pub fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |u| u.1);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// Escapes what may not be in an address but is on some sites, such as spaces
/// in the names of images.
fn valid(url: &str) -> String {
    let mut out = String::new();
    for c in url.trim().chars() {
        if c.is_ascii_graphic() && !matches!(c, '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}') {
            out.push(c);
        } else {
            out += &escape(c.encode_utf8(&mut [0; 4]));
        }
    }
    out
}

/// Escapes text for use inside an address or a form.
pub fn escape(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(b as char),
            _ => out += &format!("%{b:02X}"),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(host("https://a.b:80/c?d"), "a.b:80");
        assert_eq!(host("http://a.b?c"), "a.b");
        assert_eq!(escape("Ніч & 1"), "%D0%9D%D1%96%D1%87%20%26%201");
        assert_eq!([b"a" as &[u8], b"ab", b"abc"].map(base64), ["YQ==", "YWI=", "YWJj"]);
        set_key("http://nas:1", Some("k"));
        assert_eq!(key_for("http://nas:1/api?x"), Some(("k".into(), None)));
        assert_eq!(key_for("http://nas:12/api"), None);
        assert_eq!(valid("https://a.b/1 і%20.png?c=[d]"), "https://a.b/1%20%D1%96%20.png?c=[d]");
    }
}
