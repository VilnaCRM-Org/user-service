use shared_domain::port::sampling::{PoolProbe, PoolUsage};
use test_support::log::LogRecorder;

use super::*;

#[derive(Debug)]
struct FullPool;

impl PoolProbe for FullPool {
    fn usage(&self) -> PoolUsage {
        PoolUsage {
            max: 7,
            open: 5,
            idle: 2,
        }
    }
}

#[tokio::test]
async fn the_sampler_runs_until_the_stop_flag_is_set() {
    let metrics = Arc::new(PrometheusMetrics::new());
    let sampler = Sampler::new(
        Arc::<PrometheusMetrics>::clone(&metrics),
        Duration::from_millis(10),
    )
    .with_pool(Arc::new(FullPool));
    let (stop, stopping) = watch::channel(false);

    let task = tokio::spawn(sample_until(sampler, stopping));
    let waited = tokio::time::timeout(Duration::from_secs(5), async {
        while !metrics
            .render()
            .contains("\nuser_service_db_pool_max_connections 7\n")
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "the sampler wrote no gauge");
    assert!(!task.is_finished());
    stop.send_replace(true);

    assert!(
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .is_ok_and(|joined| joined.is_ok())
    );
}

#[test]
fn the_listening_addresses_the_mode_and_the_version_are_logged() {
    let (recorder, _guard) = LogRecorder::install();

    log_listening(
        "127.0.0.1:8080".parse().unwrap(),
        "127.0.0.1:9090".parse().unwrap(),
        "test",
    );

    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::INFO);
    assert_eq!(lines[0].message, "listening");
    assert_eq!(lines[0].field("addr"), Some("127.0.0.1:8080"));
    assert_eq!(lines[0].field("management_addr"), Some("127.0.0.1:9090"));
    assert_eq!(lines[0].field("env"), Some("test"));
    assert_eq!(lines[0].field("version"), Some(env!("CARGO_PKG_VERSION")));
}

#[test]
fn an_implicit_grant_that_is_switched_on_is_warned_about() {
    let (recorder, _guard) = LogRecorder::install();

    warn_of_ignored_implicit_grant(false);
    warn_of_ignored_implicit_grant(true);

    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::WARN);
    assert_eq!(lines[0].message, IMPLICIT_GRANT_IGNORED);
}

mod connections {
    use axum::extract::ConnectInfo;
    use axum::routing::get;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpStream;

    use super::*;

    const HEADER_READ_TIMEOUT: Duration = Duration::from_millis(300);
    const PATIENCE: Duration = Duration::from_secs(5);

    async fn peer(ConnectInfo(peer): ConnectInfo<SocketAddr>) -> String {
        peer.to_string()
    }

    async fn started() -> (
        SocketAddr,
        watch::Sender<bool>,
        JoinHandle<std::io::Result<()>>,
    ) {
        let listener = bind(IpAddr::from([127, 0, 0, 1]), 0).await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, stopping) = watch::channel(false);
        let router = axum::Router::new().route("/peer", get(peer));
        let server = spawn_server(listener, router, HEADER_READ_TIMEOUT, None, stopping);
        (address, stop, server)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "the test is the client of the server it started"
    )]
    async fn connect(address: SocketAddr) -> std::io::Result<TcpStream> {
        TcpStream::connect(address).await
    }

    async fn read_to_end(stream: &mut TcpStream) -> String {
        let mut answer = Vec::new();
        drop(
            tokio::time::timeout(PATIENCE, stream.read_to_end(&mut answer))
                .await
                .expect("the server kept the connection open"),
        );
        String::from_utf8_lossy(&answer).into_owned()
    }

    async fn status_line_with_a_header_of(bytes: usize) -> String {
        let (address, stop, server) = started().await;
        let mut stream = connect(address).await.unwrap();
        let request = format!(
            "GET /peer HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nX-Pad: {}\r\n\r\n",
            "a".repeat(bytes)
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let answer = read_to_end(&mut stream).await;
        stop.send_replace(true);
        server.await.unwrap().unwrap();
        answer.lines().next().unwrap_or_default().to_owned()
    }

    #[tokio::test]
    async fn a_request_head_is_read_up_to_the_buffer_bound_and_no_further() {
        let within = status_line_with_a_header_of(MAX_BUFFERED_BYTES - 1024).await;
        let over = status_line_with_a_header_of(MAX_BUFFERED_BYTES).await;

        assert_eq!(within, "HTTP/1.1 200 OK");
        assert_eq!(over, "HTTP/1.1 431 Request Header Fields Too Large");
    }

    #[tokio::test]
    async fn a_client_that_does_not_finish_the_request_head_is_disconnected() {
        let (address, stop, server) = started().await;
        let mut stream = connect(address).await.unwrap();
        stream
            .write_all(b"GET /peer HTTP/1.1\r\nHost: localhost\r\nX-Slow: 1\r\n")
            .await
            .unwrap();
        let started = tokio::time::Instant::now();

        let answer = read_to_end(&mut stream).await;

        assert!(started.elapsed() < PATIENCE, "{answer}");
        assert!(
            !answer.contains("200 OK"),
            "an incomplete request was answered: {answer}"
        );
        stop.send_replace(true);
        assert!(server.await.is_ok());
    }

    #[tokio::test]
    async fn a_client_that_sends_a_complete_head_is_served_with_its_address() {
        let (address, stop, server) = started().await;
        let mut stream = connect(address).await.unwrap();
        stream
            .write_all(b"GET /peer HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let local = stream.local_addr().unwrap();

        let answer = read_to_end(&mut stream).await;

        assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
        assert!(answer.ends_with(&local.to_string()), "{answer}");
        stop.send_replace(true);
        assert!(server.await.is_ok());
    }

    #[tokio::test]
    async fn a_stop_waits_for_the_connections_that_are_open() {
        let (address, stop, server) = started().await;
        let mut stream = connect(address).await.unwrap();
        stream
            .write_all(b"GET /peer HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .await
            .unwrap();
        let mut head = [0_u8; 15];
        stream.read_exact(&mut head).await.unwrap();
        assert_eq!(&head, b"HTTP/1.1 200 OK");

        stop.send_replace(true);

        drop(read_to_end(&mut stream).await);
        assert!(
            tokio::time::timeout(PATIENCE, server)
                .await
                .is_ok_and(|joined| joined.is_ok_and(|served| served.is_ok()))
        );
        assert!(
            connect(address).await.is_err(),
            "the listener still accepts"
        );
    }
}
