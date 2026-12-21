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
}

/// What a missing page (404) is reported as.
pub const GONE: &str = "The site no longer has this";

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
        let sent = match body {
            Send::Nothing => {
                let request = self.agent.get(url);
                if referer.is_empty() { request } else { request.header(REFERER, referer) }.call()
            }
            Send::Form(b) => self.agent.post(url).header(CONTENT_TYPE, "application/x-www-form-urlencoded").send(b),
            Send::Json(b) => self.agent.post(url).header(CONTENT_TYPE, "application/json").send(b),
        };
        let mut reply = sent.map_err(|e| (explain(&e), true))?;
        match reply.status().as_u16() {
            200..300 => {}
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
    }
}
