//! The Valkey adapter after a restart of the server, against a fake server that records the commands
//! it receives and that, once stopped, closes every connection as a restart does.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use shared_domain::port::kv::{KeyValueError, KeyValueStore as _};
use shared_infrastructure::valkey::{ValkeySettings, ValkeyStore};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};

const TTL: Duration = Duration::from_secs(60);
const RETRY_AFTER: Duration = Duration::from_secs(3);
/// Longer than the idle time after which the store checks a connection before it reuses it.
const IDLE: Duration = Duration::from_millis(1300);

struct Fake {
    commands: Arc<Mutex<Vec<String>>>,
    task: JoinHandle<()>,
}

impl Fake {
    /// Listens on `port` (0 for any), answering an error to the command `error_on`.
    async fn start(port: u16, error_on: Option<&'static str>) -> (Self, u16) {
        Self::start_with(port, error_on, None).await
    }

    /// Listens on `port` (0 for any), answering an error to the command `error_on` and nothing to the
    /// command `silent_on`.
    #[expect(
        clippy::disallowed_methods,
        reason = "a server that restarts on purpose needs a listener of its own"
    )]
    async fn start_with(
        port: u16,
        error_on: Option<&'static str>,
        silent_on: Option<&'static str>,
    ) -> (Self, u16) {
        let listener = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let commands = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&commands);
        let task = tokio::spawn(async move {
            let mut connections = JoinSet::new();
            while let Ok((stream, _)) = listener.accept().await {
                connections.spawn(serve(stream, Arc::clone(&seen), error_on, silent_on));
            }
        });
        (Self { commands, task }, port)
    }

    async fn stop(self) {
        self.task.abort();
        drop(self.task.await);
        tokio::task::yield_now().await;
    }

    fn seen(&self, name: &str) -> usize {
        self.commands
            .lock()
            .unwrap()
            .iter()
            .filter(|seen| seen.as_str() == name)
            .count()
    }
}

/// The number that follows the one-character prefix of a RESP line.
fn number(line: &str) -> usize {
    line.trim().get(1..).unwrap().parse().unwrap()
}

async fn serve(
    stream: TcpStream,
    seen: Arc<Mutex<Vec<String>>>,
    error_on: Option<&str>,
    silent_on: Option<&str>,
) {
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read);
    let mut line = String::new();
    loop {
        line.clear();
        if read.read_line(&mut line).await.unwrap_or(0) == 0 {
            return;
        }
        let mut words = Vec::new();
        for _ in 0..number(&line) {
            line.clear();
            read.read_line(&mut line).await.unwrap();
            let length = number(&line);
            let mut word = vec![0; length.saturating_add(2)];
            read.read_exact(&mut word).await.unwrap();
            word.truncate(length);
            words.push(String::from_utf8(word).unwrap());
        }
        let name = words.first().unwrap().to_uppercase();
        seen.lock().unwrap().push(name.clone());
        if silent_on == Some(name.as_str()) {
            continue;
        }
        let reply: &[u8] = match name.as_str() {
            _ if error_on == Some(name.as_str()) => b"-ERR boom\r\n",
            "GET" | "GETDEL" => b"$1\r\nv\r\n",
            "DEL" => b":1\r\n",
            "EVAL" | "EVALSHA" => b"*2\r\n:1\r\n:1000\r\n",
            "PING" => b"+PONG\r\n",
            _ => b"+OK\r\n",
        };
        write.write_all(reply).await.unwrap();
    }
}

fn store(port: u16) -> ValkeyStore {
    ValkeyStore::new(ValkeySettings {
        url: format!("redis://127.0.0.1:{port}"),
        connect_timeout: Duration::from_millis(500),
        command_timeout: Duration::from_millis(500),
        retry_after: RETRY_AFTER,
        ca_pem: None,
    })
    .unwrap()
}

const UNAVAILABLE: KeyValueError = KeyValueError::Unavailable {
    retry_after: RETRY_AFTER,
};

#[tokio::test]
async fn an_idle_connection_that_died_is_replaced_before_a_command_that_must_not_repeat() {
    let (first, port) = Fake::start(0, None).await;
    let store = store(port);
    assert_eq!(store.get("k").await, Ok(Some("v".to_owned())));
    first.stop().await;
    let (second, _) = Fake::start(port, None).await;
    tokio::time::sleep(IDLE).await;

    let window = store.increment_with_window("k", TTL).await.unwrap();

    assert_eq!(window.count, 1);
    assert_eq!(
        second.seen("PING"),
        0,
        "the probe ran on the dead connection"
    );
    assert_eq!(second.seen("EVALSHA") + second.seen("EVAL"), 1);
}

#[tokio::test]
async fn a_live_idle_connection_is_kept_after_the_probe() {
    let (server, port) = Fake::start(0, None).await;
    let store = store(port);
    assert_eq!(store.get("k").await, Ok(Some("v".to_owned())));
    tokio::time::sleep(IDLE).await;

    assert_eq!(store.get_and_delete("k").await, Ok(Some("v".to_owned())));

    assert_eq!(server.seen("PING"), 1);
    assert_eq!(server.seen("GETDEL"), 1);
}

#[tokio::test]
async fn a_read_and_a_write_are_retried_once_on_a_fresh_connection_after_a_dropped_one() {
    let (first, port) = Fake::start(0, None).await;
    let store = store(port);
    assert_eq!(store.get("k").await, Ok(Some("v".to_owned())));
    first.stop().await;
    let (second, _) = Fake::start(port, None).await;

    assert_eq!(store.get("k").await, Ok(Some("v".to_owned())));

    second.stop().await;
    let (third, _) = Fake::start(port, None).await;
    assert_eq!(store.set("k", "w", TTL).await, Ok(()));
    assert_eq!(third.seen("SET"), 1);
}

#[tokio::test]
async fn a_command_that_must_not_repeat_is_not_retried_after_a_dropped_connection() {
    let (first, port) = Fake::start(0, None).await;
    let store = store(port);
    assert_eq!(store.get("k").await, Ok(Some("v".to_owned())));
    first.stop().await;
    let (second, _) = Fake::start(port, None).await;

    assert_eq!(store.get_and_delete("k").await, Err(UNAVAILABLE));

    assert_eq!(second.seen("GETDEL"), 0);
    assert_eq!(store.get_and_delete("k").await, Ok(Some("v".to_owned())));
    assert_eq!(second.seen("GETDEL"), 1);
}

#[tokio::test]
async fn an_error_reply_is_not_retried() {
    let (server, port) = Fake::start(0, Some("GET")).await;
    let store = store(port);

    assert_eq!(store.get("k").await, Err(UNAVAILABLE));

    assert_eq!(server.seen("GET"), 1);
}

#[tokio::test]
async fn an_idle_connection_whose_server_is_gone_is_unavailable() {
    let (server, port) = Fake::start(0, None).await;
    let store = store(port);
    assert_eq!(store.get("k").await, Ok(Some("v".to_owned())));
    server.stop().await;
    tokio::time::sleep(IDLE).await;

    assert_eq!(store.get("k").await, Err(UNAVAILABLE));
}

#[tokio::test]
async fn a_read_that_times_out_is_unavailable_and_not_retried() {
    let (server, port) = Fake::start_with(0, None, Some("GET")).await;
    let store = store(port);

    assert_eq!(store.get("k").await, Err(UNAVAILABLE));

    assert_eq!(server.seen("GET"), 1);
}

#[tokio::test]
async fn a_script_that_times_out_is_not_retried() {
    let (server, port) = Fake::start_with(0, None, Some("EVALSHA")).await;
    let store = store(port);

    let answered = store.increment_with_window("k", TTL).await;

    assert_eq!(answered.err(), Some(UNAVAILABLE));
    assert_eq!(server.seen("EVALSHA"), 1);
    assert_eq!(server.seen("EVAL"), 0);
}

#[tokio::test]
async fn a_retried_read_that_gets_an_error_reply_is_unavailable() {
    let (first, port) = Fake::start(0, None).await;
    let store = store(port);
    assert_eq!(store.get("k").await, Ok(Some("v".to_owned())));
    first.stop().await;
    let (second, _) = Fake::start(port, Some("GET")).await;

    assert_eq!(store.get("k").await, Err(UNAVAILABLE));

    assert_eq!(second.seen("GET"), 1);
}

#[tokio::test]
async fn a_read_whose_server_is_gone_is_unavailable_after_the_retry_cannot_connect() {
    let (server, port) = Fake::start(0, None).await;
    let store = store(port);
    assert_eq!(store.get("k").await, Ok(Some("v".to_owned())));
    server.stop().await;

    assert_eq!(store.get("k").await, Err(UNAVAILABLE));
}
