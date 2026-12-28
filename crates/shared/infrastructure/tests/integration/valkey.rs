use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use shared_domain::port::kv::{FailureLimits, KeyValueError, KeyValueStore as _};
use shared_infrastructure::valkey::{KEY_NAMESPACE, ValkeySettings, ValkeyStore};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

use super::support::valkey_settings;

const MINUTE: Duration = Duration::from_secs(60);
const WRITERS: usize = 8;

/// A store with the key `key` removed, so that a test starts from nothing.
async fn store_without(key: &str) -> Arc<ValkeyStore> {
    let store = Arc::new(ValkeyStore::new(valkey_settings()).unwrap());
    store.delete(key).await.unwrap();
    store
}

#[tokio::test]
async fn the_counter_counts_inside_a_window_and_never_extends_it() {
    let key = "it:valkey:window";
    let store = store_without(key).await;

    let first = store
        .increment_with_window(key, Duration::from_secs(30))
        .await
        .unwrap();
    let second = store.increment_with_window(key, MINUTE).await.unwrap();

    assert_eq!(first.count, 1);
    assert_eq!(second.count, 2);
    assert!(first.expires_in <= Duration::from_secs(30));
    assert!(second.expires_in <= first.expires_in);
    assert!(second.expires_in > Duration::ZERO);
}

#[tokio::test]
async fn the_counter_starts_over_after_its_window() {
    let key = "it:valkey:window-over";
    let store = store_without(key).await;
    let window = Duration::from_millis(150);

    store.increment_with_window(key, window).await.unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    let again = store.increment_with_window(key, window).await.unwrap();

    assert_eq!(again.count, 1);
}

#[tokio::test]
async fn a_counter_that_lost_its_expiry_gets_the_window_again() {
    let key = "it:valkey:persisted";
    let store = store_without(key).await;
    store.set(key, "5", MINUTE).await.unwrap();
    persist(key).await;

    let window = store.increment_with_window(key, MINUTE).await.unwrap();

    assert_eq!(window.count, 6);
    assert!(window.expires_in > Duration::ZERO);
}

/// Removes the expiry of `key` through a second connection of the stack.
async fn persist(key: &str) {
    let client = redis::Client::open(super::support::valkey_url()).unwrap();
    let mut connection = client.get_multiplexed_async_connection().await.unwrap();
    let persisted: i64 = redis::cmd("PERSIST")
        .arg(format!("{KEY_NAMESPACE}{key}"))
        .query_async(&mut connection)
        .await
        .unwrap();
    assert_eq!(persisted, 1);
}

#[tokio::test]
async fn parallel_increments_each_get_their_own_count() {
    let key = "it:valkey:parallel";
    let store = store_without(key).await;

    let mut tasks = Vec::new();
    for _writer in 0..WRITERS {
        let store = Arc::clone(&store);
        tasks.push(tokio::spawn(async move {
            store
                .increment_with_window(key, MINUTE)
                .await
                .unwrap()
                .count
        }));
    }
    let mut counts = Vec::new();
    for task in tasks {
        counts.push(task.await.unwrap());
    }
    counts.sort_unstable();

    assert_eq!(counts, (1..=8).collect::<Vec<u64>>());
}

#[tokio::test]
async fn set_if_absent_stores_once_and_never_refreshes_the_ttl() {
    let key = "it:valkey:nx";
    let store = store_without(key).await;

    assert!(
        store
            .set_if_absent(key, "a", Duration::from_millis(500))
            .await
            .unwrap()
    );
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(!store.set_if_absent(key, "b", MINUTE).await.unwrap());
    assert_eq!(store.get(key).await.unwrap(), Some("a".to_owned()));
    tokio::time::sleep(Duration::from_millis(500)).await;

    assert_eq!(store.get(key).await.unwrap(), None);
}

#[tokio::test]
async fn parallel_set_if_absent_has_one_winner() {
    let key = "it:valkey:nx-parallel";
    let store = store_without(key).await;

    let mut tasks = Vec::new();
    for _writer in 0..WRITERS {
        let store = Arc::clone(&store);
        tasks.push(tokio::spawn(async move {
            store.set_if_absent(key, "x", MINUTE).await.unwrap()
        }));
    }
    let mut winners = 0_u32;
    for task in tasks {
        winners += u32::from(task.await.unwrap());
    }

    assert_eq!(winners, 1);
}

#[tokio::test]
async fn a_value_is_set_read_and_deleted() {
    let key = "it:valkey:value";
    let store = store_without(key).await;

    store.set(key, "{\"a\":1}", MINUTE).await.unwrap();
    assert_eq!(store.get(key).await.unwrap(), Some("{\"a\":1}".to_owned()));
    store.set(key, "2", MINUTE).await.unwrap();
    assert_eq!(store.get(key).await.unwrap(), Some("2".to_owned()));

    assert!(store.delete(key).await.unwrap());
    assert!(!store.delete(key).await.unwrap());
    assert_eq!(store.get(key).await.unwrap(), None);
}

#[tokio::test]
async fn parallel_get_and_delete_hands_the_value_to_one_caller() {
    let key = "it:valkey:take";
    let store = store_without(key).await;
    store.set(key, "once", MINUTE).await.unwrap();

    let mut tasks = Vec::new();
    for _writer in 0..WRITERS {
        let store = Arc::clone(&store);
        tasks.push(tokio::spawn(async move {
            store.get_and_delete(key).await.unwrap()
        }));
    }
    let mut taken = Vec::new();
    for task in tasks {
        taken.extend(task.await.unwrap());
    }

    assert_eq!(taken, vec!["once".to_owned()]);
}

#[tokio::test]
async fn a_failed_command_is_unavailable_and_the_next_call_reconnects() {
    let key = "it:valkey:rejected";
    let store = store_without(key).await;

    let rejected = store.set(key, "v", Duration::MAX).await;
    let after = store.set(key, "v", MINUTE).await;

    assert_eq!(
        rejected,
        Err(KeyValueError::Unavailable {
            retry_after: Duration::from_secs(1)
        })
    );
    assert_eq!(after, Ok(()));
}

const FAILURES: FailureLimits = FailureLimits {
    window: MINUTE,
    max_attempts: 5,
    lock_ttl: Duration::from_secs(30),
};

#[tokio::test]
async fn parallel_failures_lock_once_and_never_count_past_the_limit() {
    let (counter, lock) = ("it:valkey:failures", "it:valkey:failures-lock");
    let store = store_without(counter).await;
    store.delete(lock).await.unwrap();

    let mut tasks = Vec::new();
    for _failure in 0..20 {
        let store = Arc::clone(&store);
        tasks.push(tokio::spawn(async move {
            store.count_failure(counter, lock, FAILURES).await.unwrap()
        }));
    }
    let mut answers = Vec::new();
    for task in tasks {
        answers.push(task.await.unwrap());
    }

    assert_eq!(answers.iter().filter(|locked| !**locked).count(), 4);
    assert_eq!(answers.iter().filter(|locked| **locked).count(), 16);
    assert_eq!(store.get(counter).await.unwrap(), None);
    assert_eq!(store.get(lock).await.unwrap(), Some("1".to_owned()));
}

/// The commands (as words) at the front of `buffer`, and how many bytes they took.
fn take_command(buffer: &[u8]) -> Option<(Vec<String>, usize)> {
    let text = std::str::from_utf8(buffer).ok()?;
    let mut rest = text;
    let (head, tail) = rest.split_once("\r\n")?;
    let count: usize = head.strip_prefix('*')?.parse().ok()?;
    rest = tail;
    let mut words = Vec::new();
    for _ in 0..count {
        let (head, tail) = rest.split_once("\r\n")?;
        let length: usize = head.strip_prefix('$')?.parse().ok()?;
        let word = tail.get(..length)?;
        rest = tail.get(length..)?.strip_prefix("\r\n")?;
        words.push(word.to_owned());
    }
    Some((words, text.len().saturating_sub(rest.len())))
}

/// What the refusing server answers to a command: the handshake is accepted, the rest refused.
fn answer_to(words: &[String]) -> &'static [u8] {
    let handshake = matches!(
        words
            .first()
            .map(|word| word.to_ascii_uppercase())
            .as_deref(),
        Some("CLIENT" | "HELLO" | "AUTH" | "SELECT")
    );
    if handshake {
        b"+OK\r\n"
    } else {
        b"-ERR refused\r\n"
    }
}

async fn serve(mut stream: tokio::net::TcpStream) {
    let mut pending = Vec::new();
    let mut chunk = [0_u8; 4096];
    while let Ok(read) = stream.read(&mut chunk).await {
        if read == 0 {
            return;
        }
        pending.extend_from_slice(chunk.get(..read).unwrap_or_default());
        while let Some((words, used)) = take_command(&pending) {
            pending.drain(..used);
            if stream.write_all(answer_to(&words)).await.is_err() {
                return;
            }
        }
    }
}

/// A server that accepts connections, counts them and refuses every command but the handshake.
#[expect(
    clippy::disallowed_methods,
    reason = "a server that fails on purpose needs a listener of its own"
)]
async fn refusing_server() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("redis://{}/0", listener.local_addr().unwrap());
    let accepted = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&accepted);
    tokio::spawn(async move {
        loop {
            let Ok((stream, _peer)) = listener.accept().await else {
                return;
            };
            counter.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(serve(stream));
        }
    });
    (url, accepted)
}

#[tokio::test]
async fn a_failed_command_drops_the_connection_so_that_the_next_call_opens_a_new_one() {
    let (url, accepted) = refusing_server().await;
    let store = ValkeyStore::new(ValkeySettings {
        url,
        connect_timeout: Duration::from_secs(5),
        command_timeout: Duration::from_secs(5),
        retry_after: Duration::from_secs(1),
        ca_pem: None,
    })
    .unwrap();
    let unavailable = Err(KeyValueError::Unavailable {
        retry_after: Duration::from_secs(1),
    });

    assert_eq!(store.get("k").await, unavailable);
    assert_eq!(accepted.load(Ordering::SeqCst), 1);
    assert_eq!(store.get("k").await, unavailable);
    assert_eq!(accepted.load(Ordering::SeqCst), 2);
}

/// A server that accepts connections, counts them and never answers: a Sentinel that is silent.
#[expect(
    clippy::disallowed_methods,
    reason = "a server that fails on purpose needs a listener of its own"
)]
async fn silent_server() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let accepted = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&accepted);
    tokio::spawn(async move {
        while let Ok((stream, _peer)) = listener.accept().await {
            counter.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                std::future::pending::<()>().await;
                drop(stream);
            });
        }
    });
    (address, accepted)
}

#[tokio::test]
async fn a_silent_sentinel_is_asked_again_inside_the_connect_timeout() {
    let (address, accepted) = silent_server().await;
    let store = ValkeyStore::new(ValkeySettings {
        url: format!("redis+sentinel://{address}/valkey"),
        connect_timeout: Duration::from_millis(1500),
        command_timeout: Duration::from_millis(250),
        retry_after: Duration::from_secs(1),
        ca_pem: None,
    })
    .unwrap();

    let started = tokio::time::Instant::now();
    let answer = store.get("k").await;
    let elapsed = started.elapsed();

    assert!(answer.is_err());
    assert_eq!(accepted.load(Ordering::SeqCst), 2);
    assert!(
        elapsed >= Duration::from_millis(1400) && elapsed < Duration::from_millis(2500),
        "{elapsed:?}"
    );
}

/// The RESP array of `items` as bulk strings.
fn bulk_strings(items: &[&str]) -> String {
    let bulks: Vec<String> = items
        .iter()
        .map(|item| format!("${}\r\n{item}\r\n", item.len()))
        .collect();
    format!("*{}\r\n{}", items.len(), bulks.concat())
}

/// What the Sentinel of the stalling group, or its primary on `port`, answers to a command.
fn group_reply(words: &[String], sentinel: bool, port: u16) -> String {
    let command = words.first().map(|word| word.to_ascii_uppercase());
    match command.as_deref() {
        Some("ROLE") if sentinel => "*2\r\n$8\r\nsentinel\r\n*0\r\n".to_owned(),
        Some("ROLE") => "*3\r\n$6\r\nmaster\r\n:0\r\n*0\r\n".to_owned(),
        Some("SENTINEL") => {
            let port = port.to_string();
            let primary = [
                "name",
                "valkey",
                "ip",
                "127.0.0.1",
                "port",
                &port,
                "flags",
                "master",
            ];
            format!("*1\r\n{}", bulk_strings(&primary))
        }
        Some("GET") => "$-1\r\n".to_owned(),
        _ => "+OK\r\n".to_owned(),
    }
}

/// Answers one connection of the group; while `stalled` it reads and says nothing.
async fn serve_stalling(
    mut stream: tokio::net::TcpStream,
    stalled: Arc<AtomicBool>,
    sentinel: bool,
    port: u16,
) {
    let mut pending = Vec::new();
    let mut chunk = [0_u8; 4096];
    while let Ok(read) = stream.read(&mut chunk).await {
        if read == 0 {
            return;
        }
        pending.extend_from_slice(chunk.get(..read).unwrap_or_default());
        while let Some((words, used)) = take_command(&pending) {
            pending.drain(..used);
            if stalled.load(Ordering::SeqCst) {
                continue;
            }
            let reply = group_reply(&words, sentinel, port);
            if stream.write_all(reply.as_bytes()).await.is_err() {
                return;
            }
        }
    }
}

/// A Sentinel and its primary that both fall silent while the flag is set. The URL names the
/// Sentinel.
#[expect(
    clippy::disallowed_methods,
    reason = "a server that fails on purpose needs a listener of its own"
)]
async fn stalling_group() -> (String, Arc<AtomicBool>) {
    let sentinel = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let primary = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("redis+sentinel://{}/valkey", sentinel.local_addr().unwrap());
    let port = primary.local_addr().unwrap().port();
    let stalled = Arc::new(AtomicBool::new(false));
    for (listener, is_sentinel) in [(sentinel, true), (primary, false)] {
        let stalled = Arc::clone(&stalled);
        tokio::spawn(async move {
            while let Ok((stream, _peer)) = listener.accept().await {
                tokio::spawn(serve_stalling(
                    stream,
                    Arc::clone(&stalled),
                    is_sentinel,
                    port,
                ));
            }
        });
    }
    (url, stalled)
}

#[tokio::test]
async fn the_first_call_after_a_stall_works_again() {
    let (url, stalled) = stalling_group().await;
    let store = ValkeyStore::new(ValkeySettings {
        url,
        connect_timeout: Duration::from_millis(1500),
        command_timeout: Duration::from_millis(250),
        retry_after: Duration::from_secs(1),
        ca_pem: None,
    })
    .unwrap();
    assert_eq!(store.get("k").await, Ok(None));

    stalled.store(true, Ordering::SeqCst);
    // The cached connection times out, then a new one cannot be opened.
    assert!(store.get("k").await.is_err());
    assert!(store.get("k").await.is_err());
    stalled.store(false, Ordering::SeqCst);

    assert_eq!(store.get("k").await, Ok(None));
}

/// What the log of a test writes, kept in memory.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn a_failed_ping_is_logged_when_the_caller_gives_up_during_the_reconnect() {
    let log = Log::default();
    let writer = log.clone();
    let _guard = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish(),
    );
    let (url, stalled) = stalling_group().await;
    let store = ValkeyStore::new(ValkeySettings {
        url,
        connect_timeout: Duration::from_millis(1500),
        command_timeout: Duration::from_millis(250),
        retry_after: Duration::from_secs(1),
        ca_pem: None,
    })
    .unwrap();
    assert_eq!(store.get("k").await, Ok(None));
    // Longer than a connection may idle before it is checked with `PING`.
    tokio::time::sleep(Duration::from_millis(1100)).await;

    stalled.store(true, Ordering::SeqCst);
    let given_up = tokio::time::timeout(Duration::from_millis(600), store.get("k")).await;

    assert!(given_up.is_err());
    let written = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(written.contains("stage=\"ping\""), "{written}");
}

#[tokio::test]
async fn several_keys_are_deleted_in_one_call_and_the_live_ones_are_counted() {
    let store = ValkeyStore::new(valkey_settings()).unwrap();
    let keys = ["it:kv:many:a", "it:kv:many:b", "it:kv:many:missing"].map(str::to_owned);
    let ttl = Duration::from_secs(60);
    store.set(&keys[0], "1", ttl).await.unwrap();
    store.set(&keys[1], "2", ttl).await.unwrap();

    assert_eq!(store.delete_many(&keys).await, Ok(2));
    assert_eq!(store.get(&keys[0]).await, Ok(None));
    assert_eq!(store.get(&keys[1]).await, Ok(None));
    assert_eq!(store.delete_many(&keys).await, Ok(0));
}

/// Serves one connection: the handshake is accepted, a `DEL` ends the connection when `drops`
/// and is answered `:2` otherwise.
async fn serve_dropping(mut stream: tokio::net::TcpStream, drops: bool) {
    let mut pending = Vec::new();
    let mut chunk = [0_u8; 4096];
    while let Ok(read) = stream.read(&mut chunk).await {
        if read == 0 {
            return;
        }
        pending.extend_from_slice(chunk.get(..read).unwrap_or_default());
        while let Some((words, used)) = take_command(&pending) {
            pending.drain(..used);
            let is_delete = words
                .first()
                .is_some_and(|word| word.eq_ignore_ascii_case("DEL"));
            if is_delete && drops {
                return;
            }
            let answer: &[u8] = if is_delete {
                b":2\r\n"
            } else {
                answer_to(&words)
            };
            if stream.write_all(answer).await.is_err() {
                return;
            }
        }
    }
}

/// A server that drops the first connection at its first `DEL`; later connections answer it.
/// The counter is the connections accepted.
#[expect(
    clippy::disallowed_methods,
    reason = "a server that fails on purpose needs a listener of its own"
)]
async fn dropping_server() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("redis://{}/0", listener.local_addr().unwrap());
    let accepted = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&accepted);
    tokio::spawn(async move {
        loop {
            let Ok((stream, _peer)) = listener.accept().await else {
                return;
            };
            let first = counter.fetch_add(1, Ordering::SeqCst) == 0;
            tokio::spawn(serve_dropping(stream, first));
        }
    });
    (url, accepted)
}

fn dropping_store(url: String) -> ValkeyStore {
    ValkeyStore::new(ValkeySettings {
        url,
        connect_timeout: Duration::from_secs(5),
        command_timeout: Duration::from_secs(5),
        retry_after: Duration::from_secs(1),
        ca_pem: None,
    })
    .unwrap()
}

#[tokio::test]
async fn deleting_many_keys_is_sent_again_once_after_a_lost_connection() {
    let (url, accepted) = dropping_server().await;
    let store = dropping_store(url);
    let keys = ["a".to_owned(), "b".to_owned()];

    assert_eq!(store.delete_many(&keys).await, Ok(2));
    assert_eq!(accepted.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn deleting_one_key_is_not_sent_again_because_its_answer_decides() {
    let (url, accepted) = dropping_server().await;
    let store = dropping_store(url);

    assert!(store.delete("a").await.is_err());
    assert_eq!(accepted.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn the_time_left_of_a_key_is_reported_while_it_lives() {
    let key = "it:valkey:expires-in";
    let store = store_without(key).await;

    let absent = store.expires_in(key).await.unwrap();
    store.set(key, "v", MINUTE).await.unwrap();
    let live = store.expires_in(key).await.unwrap().unwrap();

    assert_eq!(absent, None);
    assert!(live <= MINUTE && live > Duration::from_secs(50), "{live:?}");
}
