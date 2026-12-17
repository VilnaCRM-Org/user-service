//! A social provider served on a local port, for tests of the HTTP clients.
//!
//! The server answers the three calls a client makes (`POST /token`, `GET /userinfo` and
//! `GET /emails`) with the scripted replies and records every request it gets. It is a small
//! HTTP/1.1 server over `std::net` (one thread per connection, `Connection: close`), so the
//! support crate needs no HTTP framework. No test calls a real provider.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

/// One scripted answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// The status.
    pub status: u16,
    /// The body.
    pub body: String,
    /// The `Content-Type`.
    pub content_type: String,
    /// How long the server waits before it answers.
    pub delay: Duration,
}

impl Reply {
    /// A JSON answer.
    #[must_use]
    pub fn json(status: u16, body: &str) -> Self {
        Self {
            status,
            body: body.to_owned(),
            content_type: "application/json".to_owned(),
            delay: Duration::ZERO,
        }
    }

    /// The same answer after `delay`.
    #[must_use]
    pub const fn after(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
}

/// A request the server got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    /// The method.
    pub method: String,
    /// The path.
    pub path: String,
    /// The raw query string.
    pub query: String,
    /// The headers, lower-cased names.
    pub headers: Vec<(String, String)>,
    /// The body as text.
    pub body: String,
}

impl Recorded {
    /// The value of a header.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    /// The value of a field of the form-encoded body.
    #[must_use]
    pub fn form(&self, name: &str) -> Option<String> {
        self.body.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key == name).then(|| decode(value))
        })
    }
}

/// Percent-decodes a form value (`+` is a space).
fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        let hex = bytes
            .get(index.saturating_add(1)..index.saturating_add(3))
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        let (decoded, width) = match (byte, hex) {
            (b'%', Some(decoded)) => (decoded, 3),
            (b'+', _) => (b' ', 1),
            _ => (byte, 1),
        };
        out.push(decoded);
        index = index.saturating_add(width);
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Debug, Default)]
struct Script {
    replies: Vec<Reply>,
    calls: usize,
}

impl Script {
    /// The reply of the next call: the scripted ones in turn, the last one for ever.
    fn next(&mut self) -> Option<Reply> {
        let reply = self
            .replies
            .get(self.calls)
            .or_else(|| self.replies.last())
            .cloned();
        self.calls = self.calls.saturating_add(1);
        reply
    }
}

#[derive(Debug, Default)]
struct Shared {
    token: Script,
    userinfo: Script,
    emails: Script,
    requests: Vec<Recorded>,
}

/// A provider on `127.0.0.1`.
#[derive(Debug)]
pub struct ProviderServer {
    address: SocketAddr,
    shared: Arc<Mutex<Shared>>,
    stopping: Arc<AtomicBool>,
    acceptor: Option<JoinHandle<()>>,
}

impl ProviderServer {
    /// Starts the server on a free port. It answers 404 to a call that has no scripted reply.
    ///
    /// # Panics
    ///
    /// When no local port can be bound, which a test cannot work around.
    #[must_use]
    #[expect(
        clippy::disallowed_methods,
        reason = "the server of a test provider is a local socket"
    )]
    pub fn start() -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let stopping = Arc::new(AtomicBool::new(false));
        let listener = TcpListener::bind("127.0.0.1:0").expect("a local port is free");
        let address = listener
            .local_addr()
            .expect("a bound listener has an address");
        let acceptor = {
            let shared = Arc::clone(&shared);
            let stopping = Arc::clone(&stopping);
            std::thread::spawn(move || accept(&listener, &shared, &stopping))
        };
        Self {
            address,
            shared,
            stopping,
            acceptor: Some(acceptor),
        }
    }

    /// `http://127.0.0.1:<port>`.
    #[must_use]
    pub fn base_url(&self) -> String {
        format!("http://{}", self.address)
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Scripts the answers of `POST /token`.
    pub fn script_token(&self, replies: Vec<Reply>) {
        self.lock().token = Script { replies, calls: 0 };
    }

    /// Scripts the answers of `GET /userinfo`.
    pub fn script_userinfo(&self, replies: Vec<Reply>) {
        self.lock().userinfo = Script { replies, calls: 0 };
    }

    /// Scripts the answers of `GET /emails`.
    pub fn script_emails(&self, replies: Vec<Reply>) {
        self.lock().emails = Script { replies, calls: 0 };
    }

    /// The requests so far, oldest first.
    #[must_use]
    pub fn requests(&self) -> Vec<Recorded> {
        self.lock().requests.clone()
    }

    /// The requests of one path.
    #[must_use]
    pub fn requests_to(&self, path: &str) -> Vec<Recorded> {
        self.requests()
            .into_iter()
            .filter(|request| request.path == path)
            .collect()
    }
}

impl Drop for ProviderServer {
    #[expect(
        clippy::disallowed_methods,
        reason = "the connection wakes the acceptor of a local test server"
    )]
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        // A connection wakes the acceptor, which sees the flag and ends.
        drop(TcpStream::connect(self.address));
        if let Some(acceptor) = self.acceptor.take() {
            drop(acceptor.join());
        }
    }
}

fn accept(listener: &TcpListener, shared: &Arc<Mutex<Shared>>, stopping: &AtomicBool) {
    for stream in listener.incoming() {
        if stopping.load(Ordering::SeqCst) {
            return;
        }
        if let Ok(stream) = stream {
            let shared = Arc::clone(shared);
            std::thread::spawn(move || serve(stream, &shared));
        }
    }
}

/// Reads one request, records it and writes the scripted reply.
fn serve(mut stream: TcpStream, shared: &Mutex<Shared>) {
    let Some(request) = read_request(&stream) else {
        return;
    };
    let reply = {
        let mut guard = shared.lock().unwrap_or_else(PoisonError::into_inner);
        let reply = match request.path.as_str() {
            "/token" => guard.token.next(),
            "/userinfo" => guard.userinfo.next(),
            "/emails" => guard.emails.next(),
            _ => None,
        };
        guard.requests.push(request);
        reply
    };
    let reply = reply.unwrap_or_else(|| Reply::json(404, "{}"));
    std::thread::sleep(reply.delay);
    // The client may have given up (a timeout test), which is not an error of the server.
    drop(stream.write_all(&answer(&reply)));
}

fn answer(reply: &Reply) -> Vec<u8> {
    format!(
        "HTTP/1.1 {} Reply\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        reply.status,
        reply.content_type,
        reply.body.len(),
        reply.body
    )
    .into_bytes()
}

fn read_request(stream: &TcpStream) -> Option<Recorded> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_owned();
    let target = parts.next()?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (path, query) = (path.to_owned(), query.to_owned());
    let mut headers = Vec::new();
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':')?;
        headers.push((name.to_lowercase(), value.trim().to_owned()));
    }
    let length = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = vec![0_u8; length];
    reader.read_exact(&mut body).ok()?;
    Some(Recorded {
        method,
        path,
        query,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

#[cfg(test)]
mod tests;
