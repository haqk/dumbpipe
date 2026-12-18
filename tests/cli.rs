#![cfg_attr(target_os = "windows", allow(unused_imports, dead_code))]
use std::{
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    str::FromStr,
    sync::{mpsc, Arc, Barrier},
    time::{Duration, Instant},
};

use dumbpipe::EndpointTicket;
use rand::RngExt;

// binary path
fn dumbpipe_bin() -> &'static str {
    env!("CARGO_BIN_EXE_dumbpipe")
}

/// Read `n` lines from `reader`, returning the bytes read including the newlines.
///
/// This assumes that the header lines are ASCII and can be parsed byte by byte.
fn read_ascii_lines(mut n: usize, reader: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut buf = [0u8; 1];
    let mut res = Vec::new();
    loop {
        if reader.read(&mut buf)? != 1 {
            break;
        }
        let char = buf[0];
        res.push(char);
        if char != b'\n' {
            continue;
        }
        if n > 1 {
            n -= 1;
        } else {
            break;
        }
    }
    Ok(res)
}

fn wait2() -> Arc<Barrier> {
    Arc::new(Barrier::new(2))
}

/// generate a random, non privileged port
fn random_port() -> u16 {
    rand::rng().random_range(10000u16..60000)
}

/// Tests the basic functionality of the connect and listen pair
///
/// Connect and listen both write a limited amount of data and then EOF.
/// The interaction should stop when both sides have EOF'd.
#[test]
#[ignore = "flaky"]
fn connect_listen_happy() {
    // the bytes provided by the listen command
    let listen_to_connect = b"hello from listen";
    let connect_to_listen = b"hello from connect";
    let mut listen = duct::cmd(dumbpipe_bin(), ["listen"])
        .env_remove("RUST_LOG") // disable tracing
        .stdin_bytes(listen_to_connect)
        .stderr_to_stdout() //
        .reader()
        .unwrap();
    // read the first 3 lines of the header, and parse the last token as a ticket
    let header = read_ascii_lines(3, &mut listen).unwrap();
    let header = String::from_utf8(header).unwrap();
    let ticket = header.split_ascii_whitespace().last().unwrap();
    let ticket = EndpointTicket::from_str(ticket).unwrap();

    let connect = duct::cmd(dumbpipe_bin(), ["connect", &ticket.to_string()])
        .env_remove("RUST_LOG") // disable tracing
        .stdin_bytes(connect_to_listen)
        .stderr_null()
        .stdout_capture()
        .run()
        .unwrap();

    assert!(connect.status.success());
    assert!(connect.stdout.starts_with(listen_to_connect));

    let mut listen_stdout = Vec::new();
    listen.read_to_end(&mut listen_stdout).unwrap();
    assert!(listen_stdout.starts_with(connect_to_listen));
}

/// Tests the basic functionality of the connect and listen pair
///
/// Connect and listen both write a limited amount of data and then EOF.
/// The interaction should stop when both sides have EOF'd.
#[test]
#[ignore = "flaky"]
fn connect_listen_custom_alpn_happy() {
    // the bytes provided by the listen command
    let listen_to_connect = b"hello from listen";
    let connect_to_listen = b"hello from connect";
    let mut listen = duct::cmd(
        dumbpipe_bin(),
        ["listen", "--custom-alpn", "utf8:mysuperalpn/0.1.0"],
    )
    .env_remove("RUST_LOG") // disable tracing
    .stdin_bytes(listen_to_connect)
    .stderr_to_stdout() //
    .reader()
    .unwrap();
    // read the first 3 lines of the header, and parse the last token as a ticket
    let header = read_ascii_lines(3, &mut listen).unwrap();
    let header = String::from_utf8(header).unwrap();
    let ticket = header.split_ascii_whitespace().last().unwrap();
    let ticket = EndpointTicket::from_str(ticket).unwrap();

    let connect = duct::cmd(
        dumbpipe_bin(),
        [
            "connect",
            &ticket.to_string(),
            "--custom-alpn",
            "utf8:mysuperalpn/0.1.0",
        ],
    )
    .env_remove("RUST_LOG") // disable tracing
    .stdin_bytes(connect_to_listen)
    .stderr_null()
    .stdout_capture()
    .run()
    .unwrap();

    assert!(connect.status.success());
    assert!(connect.stdout.starts_with(listen_to_connect));

    let mut listen_stdout = Vec::new();
    listen.read_to_end(&mut listen_stdout).unwrap();
    assert!(listen_stdout.starts_with(connect_to_listen));
}

#[cfg(unix)]
#[test]
fn connect_listen_ctrlc_connect() {
    use nix::{
        sys::signal::{self, Signal},
        unistd::Pid,
    };
    // the bytes provided by the listen command
    let mut listen = duct::cmd(dumbpipe_bin(), ["listen"])
        .env_remove("RUST_LOG") // disable tracing
        .stdin_bytes(b"hello from listen\n")
        .stderr_to_stdout() //
        .reader()
        .unwrap();
    // read the first 3 lines of the header, and parse the last token as a ticket
    let header = read_ascii_lines(3, &mut listen).unwrap();
    let header = String::from_utf8(header).unwrap();
    let ticket = header.split_ascii_whitespace().last().unwrap();
    let ticket = EndpointTicket::from_str(ticket).unwrap();

    let mut connect = duct::cmd(dumbpipe_bin(), ["connect", &ticket.to_string()])
        .env_remove("RUST_LOG") // disable tracing
        .stderr_null()
        .stdout_capture()
        .reader()
        .unwrap();
    // wait until we get a line from the listen process
    read_ascii_lines(1, &mut connect).unwrap();
    for pid in connect.pids() {
        signal::kill(Pid::from_raw(pid as i32), Signal::SIGINT).unwrap();
    }

    let mut tmp = Vec::new();
    // we don't care about the results. This test is just to make sure that the
    // listen command stops when the connect command stops.
    listen.read_to_end(&mut tmp).ok();
    connect.read_to_end(&mut tmp).ok();
}

#[cfg(unix)]
#[test]
fn connect_listen_ctrlc_listen() {
    use std::time::Duration;

    use nix::{
        sys::signal::{self, Signal},
        unistd::Pid,
    };
    // the bytes provided by the listen command
    let mut listen = duct::cmd(dumbpipe_bin(), ["listen"])
        .env_remove("RUST_LOG") // disable tracing
        .stderr_to_stdout()
        .reader()
        .unwrap();
    // read the first 3 lines of the header, and parse the last token as a ticket
    let header = read_ascii_lines(3, &mut listen).unwrap();
    let header = String::from_utf8(header).unwrap();
    let ticket = header.split_ascii_whitespace().last().unwrap();
    let ticket = EndpointTicket::from_str(ticket).unwrap();

    let mut connect = duct::cmd(dumbpipe_bin(), ["connect", &ticket.to_string()])
        .env_remove("RUST_LOG") // disable tracing
        .stderr_null()
        .stdout_capture()
        .reader()
        .unwrap();
    std::thread::sleep(Duration::from_secs(1));
    for pid in listen.pids() {
        signal::kill(Pid::from_raw(pid as i32), Signal::SIGINT).unwrap();
    }

    let mut tmp = Vec::new();
    // we don't care about the results. This test is just to make sure that the
    // listen command stops when the connect command stops.
    listen.read_to_end(&mut tmp).ok();
    connect.read_to_end(&mut tmp).ok();
}

// TODO: figure out why this is flaky on windows
#[test]
#[cfg(unix)]
#[ignore = "flaky"]
fn listen_tcp_happy() {
    let b1 = wait2();
    let b2 = b1.clone();
    let port = random_port();
    // start a dummy tcp server and wait for a single incoming connection
    let host_port = format!("localhost:{port}");
    let host_port_2 = host_port.clone();
    std::thread::spawn(move || {
        let server = TcpListener::bind(host_port_2).unwrap();
        b1.wait();
        let (mut stream, _addr) = server.accept().unwrap();
        stream.write_all(b"hello from tcp").unwrap();
        stream.flush().unwrap();
        drop(stream);
    });
    // wait for the tcp listener to start
    b2.wait();
    // start a dumbpipe listen-tcp process
    let mut listen_tcp = duct::cmd(dumbpipe_bin(), ["listen-tcp", "--host", &host_port])
        .env_remove("RUST_LOG") // disable tracing
        .stderr_to_stdout() //
        .reader()
        .unwrap();
    let header = read_ascii_lines(4, &mut listen_tcp).unwrap();
    let header = String::from_utf8(header).unwrap();
    let ticket = header.split_ascii_whitespace().last().unwrap();
    let ticket = EndpointTicket::from_str(ticket).unwrap();
    // poke the listen-tcp process with a connect command
    let connect = duct::cmd(dumbpipe_bin(), ["connect", &ticket.to_string()])
        .env_remove("RUST_LOG") // disable tracing
        .stderr_null()
        .stdout_capture()
        .stdin_bytes(b"hello from connect")
        .run()
        .unwrap();
    assert!(connect.status.success());
    assert!(connect.stdout.starts_with(b"hello from tcp"));
}

#[test]
fn connect_tcp_happy() {
    let port = random_port();
    let host_port = format!("localhost:{port}");
    // start a dumbpipe listen process just so the connect-tcp command has something to connect to
    let mut listen = duct::cmd(dumbpipe_bin(), ["listen"])
        .env_remove("RUST_LOG") // disable tracing
        .stdin_bytes(b"hello from listen\n")
        .stderr_to_stdout() //
        .reader()
        .unwrap();
    let header = read_ascii_lines(3, &mut listen).unwrap();
    let header = String::from_utf8(header).unwrap();
    let ticket = header.split_ascii_whitespace().last().unwrap();
    let ticket = EndpointTicket::from_str(ticket).unwrap();
    let ticket = ticket.to_string();

    // start a dumbpipe connect-tcp process
    let _connect_tcp = duct::cmd(
        dumbpipe_bin(),
        ["connect-tcp", "--addr", &host_port, &ticket],
    )
    .env_remove("RUST_LOG") // disable tracing
    .stderr_to_stdout() //
    .reader()
    .unwrap();
    std::thread::sleep(Duration::from_secs(1));

    //
    let mut conn = TcpStream::connect(host_port).unwrap();
    conn.write_all(b"hello from tcp").unwrap();
    conn.flush().unwrap();
    let mut buf = Vec::new();
    conn.read_to_end(&mut buf).unwrap();
    assert_eq!(&buf, b"hello from listen\n");
}

/// An iroh relay server running in-process, listening on plain http on localhost.
struct LocalRelay {
    server: iroh_relay::server::Server,
    url: iroh::RelayUrl,
    // declared last so it is dropped after the server it drives
    _rt: tokio::runtime::Runtime,
}

impl LocalRelay {
    fn spawn() -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        // no tls config, so the relay only listens on http
        let mut relay = iroh_relay::server::RelayConfig::new((std::net::Ipv4Addr::LOCALHOST, 0));
        relay.key_cache_capacity = Some(1024);
        let mut config = iroh_relay::server::ServerConfig::default();
        config.relay = Some(relay);
        let server = rt
            .block_on(iroh_relay::server::Server::spawn(config))
            .unwrap();
        let url = format!("http://{}", server.http_addr().unwrap())
            .parse()
            .unwrap();
        Self {
            server,
            url,
            _rt: rt,
        }
    }

    /// The number of connections the relay has accepted.
    fn accepts(&self) -> u64 {
        self.server.metrics().server.accepts.get()
    }
}

/// Read the header from a listen process until the ticket line, and parse the ticket.
///
/// Unlike reading a fixed number of lines, this also works when listen prints
/// a warning before the ticket.
fn read_listen_ticket(listen: &mut impl Read) -> (String, EndpointTicket) {
    let mut header = String::new();
    loop {
        let line = read_ascii_lines(1, listen).unwrap();
        if line.is_empty() {
            panic!("listen exited before printing a ticket:\n{header}");
        }
        let line = String::from_utf8(line).unwrap();
        header.push_str(&line);
        if line.starts_with("dumbpipe connect") {
            let ticket = line.split_ascii_whitespace().last().unwrap();
            return (header, EndpointTicket::from_str(ticket).unwrap());
        }
    }
}

/// With `--relay`, both sides use only the given relay.
#[test]
fn relay_flag_uses_custom_relay() {
    let relay = LocalRelay::spawn();
    let relay_url = relay.url.to_string();

    let mut listen = duct::cmd(dumbpipe_bin(), ["listen", "--relay", &relay_url])
        .env_remove("RUST_LOG") // disable tracing
        .stdin_bytes(b"hello from listen\n")
        .stderr_to_stdout() //
        .reader()
        .unwrap();
    let (header, ticket) = read_listen_ticket(&mut listen);
    // listen came online through the local relay, and advertises only it
    assert!(
        !header.contains("Failed to connect to the home relay"),
        "listen did not connect to the local relay:\n{header}"
    );
    let relay_urls: Vec<_> = ticket.endpoint_addr().relay_urls().collect();
    assert_eq!(relay_urls, vec![&relay.url]);

    let connect = duct::cmd(
        dumbpipe_bin(),
        ["connect", "--relay", &relay_url, &ticket.to_string()],
    )
    .env_remove("RUST_LOG") // disable tracing
    .stdin_bytes(b"hello from connect\n")
    .stderr_null()
    .stdout_capture()
    .run()
    .unwrap();
    assert!(connect.stdout.starts_with(b"hello from listen\n"));

    let mut listen_stdout = Vec::new();
    listen.read_to_end(&mut listen_stdout).unwrap();
    assert!(String::from_utf8_lossy(&listen_stdout).contains("hello from connect"));

    // both endpoints connected to the local relay
    assert!(
        relay.accepts() >= 2,
        "expected both endpoints to connect to the local relay, got {} accepts",
        relay.accepts()
    );
}

/// `--disable-relays` together with `--relay` is an error.
#[test]
fn disable_relays_with_relay_flag_errors() {
    // the relay is never contacted, so it doesn't need to exist
    let output = duct::cmd(
        dumbpipe_bin(),
        [
            "listen",
            "--disable-relays",
            "--relay",
            "http://127.0.0.1:1",
        ],
    )
    .env_remove("RUST_LOG") // disable tracing
    .stdin_null()
    .stdout_null()
    .stderr_capture()
    .unchecked()
    .run()
    .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "stderr:\n{stderr}");
    assert!(stderr.contains("--relay"), "stderr:\n{stderr}");
    // it fails before printing a ticket
    assert!(!stderr.contains("dumbpipe connect"), "stderr:\n{stderr}");
}

/// With `--disable-relays`, listen advertises no relay, and connect reaches it
/// over its direct addresses alone.
#[test]
fn disable_relays_flag_connects_directly() {
    let mut listen = duct::cmd(dumbpipe_bin(), ["listen", "--disable-relays"])
        .env_remove("RUST_LOG") // disable tracing
        .stdin_bytes(b"hello from listen\n")
        .stderr_to_stdout() //
        .reader()
        .unwrap();
    let (_header, ticket) = read_listen_ticket(&mut listen);
    let addr = ticket.endpoint_addr();
    assert_eq!(addr.relay_urls().count(), 0, "ticket: {ticket}");
    assert!(addr.ip_addrs().count() > 0, "ticket: {ticket}");

    let connect = duct::cmd(
        dumbpipe_bin(),
        ["connect", "--disable-relays", &ticket.to_string()],
    )
    .env_remove("RUST_LOG") // disable tracing
    .stdin_bytes(b"hello from connect\n")
    .stderr_null()
    .stdout_capture()
    .run()
    .unwrap();
    assert!(connect.stdout.starts_with(b"hello from listen\n"));

    let mut listen_stdout = Vec::new();
    listen.read_to_end(&mut listen_stdout).unwrap();
    assert!(String::from_utf8_lossy(&listen_stdout).contains("hello from connect"));
}

/// A random secret key, hex encoded as `IROH_SECRET` takes it.
fn random_secret() -> (iroh::SecretKey, String) {
    let secret = iroh::SecretKey::generate();
    let hex = data_encoding::HEXLOWER.encode(&secret.to_bytes());
    (secret, hex)
}

/// Run `dumbpipe generate-ticket` with the given secret and extra args, and parse its ticket.
fn generate_ticket(secret: &str, args: &[&str]) -> EndpointTicket {
    let output = duct::cmd(dumbpipe_bin(), ["generate-ticket"].iter().chain(args))
        .env_remove("RUST_LOG") // disable tracing
        .env("IROH_SECRET", secret)
        .stderr_null()
        .stdout_capture()
        .run()
        .unwrap();
    let ticket = String::from_utf8(output.stdout).unwrap();
    EndpointTicket::from_str(ticket.trim()).unwrap()
}

/// With `--relay`, generate-ticket puts the relay beside the id; without it,
/// the ticket holds the id alone.
#[test]
fn generate_ticket_relay_flag_puts_relay_in_ticket() {
    let relay = LocalRelay::spawn();
    let (secret, secret_hex) = random_secret();

    let ticket = generate_ticket(&secret_hex, &["--relay", &relay.url.to_string()]);
    let addr = ticket.endpoint_addr();
    assert_eq!(addr.id, secret.public());
    let relay_urls: Vec<_> = addr.relay_urls().collect();
    assert_eq!(relay_urls, vec![&relay.url]);
    assert_eq!(addr.ip_addrs().count(), 0);

    let ticket = generate_ticket(&secret_hex, &[]);
    let addr = ticket.endpoint_addr();
    assert_eq!(addr.id, secret.public());
    assert_eq!(addr.relay_urls().count(), 0);
    assert_eq!(addr.ip_addrs().count(), 0);
}

/// generate-ticket refuses an empty relay URL, as the other subcommands do.
#[test]
fn generate_ticket_rejects_empty_relay() {
    let (_secret, secret_hex) = random_secret();
    let output = duct::cmd(dumbpipe_bin(), ["generate-ticket", "--relay", ""])
        .env_remove("RUST_LOG") // disable tracing
        .env("IROH_SECRET", &secret_hex)
        .stdout_capture()
        .stderr_capture()
        .unchecked()
        .run()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "stderr:\n{stderr}");
    assert!(stderr.contains("--relay"), "stderr:\n{stderr}");
    assert!(output.stdout.is_empty());
}

/// Start a tcp server on localhost that reads the client's bytes, answers and closes.
///
/// Returns its address, and its thread, which yields the bytes it read.
fn spawn_tcp_answer_server() -> (String, std::thread::JoinHandle<Vec<u8>>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let server_addr = server.local_addr().unwrap().to_string();
    let server_thread = std::thread::spawn(move || {
        let (mut stream, _addr) = server.accept().unwrap();
        let mut got = vec![0u8; b"hello from tcp client".len()];
        stream.read_exact(&mut got).unwrap();
        stream.write_all(b"hello from tcp server").unwrap();
        got
    });
    (server_addr, server_thread)
}

/// Connect to the port connect-tcp listens on.
///
/// connect-tcp binds its port at start; retry until it is up.
fn connect_to_connect_tcp(host_port: &str) -> TcpStream {
    (0..100)
        .find_map(|_| {
            TcpStream::connect(host_port)
                .inspect_err(|_| std::thread::sleep(Duration::from_millis(100)))
                .ok()
        })
        .expect("connect-tcp did not bind its port")
}

/// A ticket from generate-ticket with `--relay` reaches a listen-tcp started
/// with the same secret and relay, and bytes pass both ways.
#[test]
fn generated_ticket_reaches_listen_tcp_through_relay() {
    let relay = LocalRelay::spawn();
    let relay_url = relay.url.to_string();
    let (_secret, secret_hex) = random_secret();

    let (server_addr, server_thread) = spawn_tcp_answer_server();

    let mut listen_tcp = duct::cmd(
        dumbpipe_bin(),
        ["listen-tcp", "--host", &server_addr, "--relay", &relay_url],
    )
    .env_remove("RUST_LOG") // disable tracing
    .env("IROH_SECRET", &secret_hex)
    .stderr_to_stdout() //
    .reader()
    .unwrap();
    // listen-tcp prints its ticket once it is online
    let (header, _ticket) = read_listen_ticket(&mut listen_tcp);
    assert!(
        !header.contains("Failed to connect to the home relay"),
        "listen-tcp did not connect to the local relay:\n{header}"
    );

    let ticket = generate_ticket(&secret_hex, &["--relay", &relay_url]);
    let host_port = format!("127.0.0.1:{}", random_port());
    let _connect_tcp = duct::cmd(
        dumbpipe_bin(),
        [
            "connect-tcp",
            "--addr",
            &host_port,
            "--relay",
            &relay_url,
            &ticket.to_string(),
        ],
    )
    .env_remove("RUST_LOG") // disable tracing
    .stderr_to_stdout() //
    .reader()
    .unwrap();

    let mut conn = connect_to_connect_tcp(&host_port);
    conn.write_all(b"hello from tcp client").unwrap();
    conn.flush().unwrap();
    let mut buf = Vec::new();
    conn.read_to_end(&mut buf).unwrap();
    assert_eq!(&buf, b"hello from tcp server");
    assert_eq!(&server_thread.join().unwrap(), b"hello from tcp client");

    // both endpoints connected to the local relay
    assert!(
        relay.accepts() >= 2,
        "expected both endpoints to connect to the local relay, got {} accepts",
        relay.accepts()
    );
}

/// With `--relay`, connect looks up no address: an id-only ticket finds no
/// path to a listener that is online on the same relay.
#[test]
fn relay_flag_does_no_address_lookup() {
    let relay = LocalRelay::spawn();
    let relay_url = relay.url.to_string();
    let (_secret, secret_hex) = random_secret();

    let mut listen = duct::cmd(dumbpipe_bin(), ["listen", "--relay", &relay_url])
        .env_remove("RUST_LOG") // disable tracing
        .env("IROH_SECRET", &secret_hex)
        .stdin_bytes(b"hello from listen\n")
        .stderr_to_stdout() //
        .reader()
        .unwrap();
    let (_header, _ticket) = read_listen_ticket(&mut listen);

    let id_only = generate_ticket(&secret_hex, &[]);
    let connect = duct::cmd(
        dumbpipe_bin(),
        ["connect", "--relay", &relay_url, &id_only.to_string()],
    )
    .env_remove("RUST_LOG") // disable tracing
    .stdin_bytes(b"hello from connect\n")
    .stdout_capture()
    .stderr_capture()
    .unchecked()
    .run()
    .unwrap();
    let stderr = String::from_utf8_lossy(&connect.stderr);
    assert!(!connect.status.success(), "stderr:\n{stderr}");
    assert!(connect.stdout.is_empty());
}

/// Read a process's output on a thread, sending each line to the returned channel.
///
/// The thread ends at end of output, so killing the process ends it.
fn read_lines_on_thread(reader: Arc<duct::ReaderHandle>) -> mpsc::Receiver<String> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || loop {
        let line = read_ascii_lines(1, &mut &*reader).unwrap_or_default();
        if line.is_empty()
            || sender
                .send(String::from_utf8_lossy(&line).into_owned())
                .is_err()
        {
            break;
        }
    });
    receiver
}

/// Wait up to `timeout` for `lines` to yield `want`.
///
/// Returns whether it came, and every line received, for the failure message.
fn wait_for_line(lines: &mpsc::Receiver<String>, want: &str, timeout: Duration) -> (bool, String) {
    let deadline = Instant::now() + timeout;
    let mut seen = String::new();
    while let Ok(line) = lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        seen.push_str(&line);
        if line == want {
            return (true, seen);
        }
    }
    (false, seen)
}

/// listen-tcp and connect-tcp each print `dumbpipe path: direct` for a
/// connection over a direct path.
#[test]
fn tcp_connection_prints_direct_path_line() {
    let (server_addr, server_thread) = spawn_tcp_answer_server();

    let listen_tcp = Arc::new(
        duct::cmd(
            dumbpipe_bin(),
            ["listen-tcp", "--host", &server_addr, "--disable-relays"],
        )
        .env_remove("RUST_LOG") // disable tracing
        .stderr_to_stdout() //
        .unchecked()
        .reader()
        .unwrap(),
    );
    let (_header, ticket) = read_listen_ticket(&mut &*listen_tcp);
    let listen_lines = read_lines_on_thread(listen_tcp.clone());

    let host_port = format!("127.0.0.1:{}", random_port());
    let connect_tcp = Arc::new(
        duct::cmd(
            dumbpipe_bin(),
            [
                "connect-tcp",
                "--addr",
                &host_port,
                "--disable-relays",
                &ticket.to_string(),
            ],
        )
        .env_remove("RUST_LOG") // disable tracing
        .stderr_to_stdout() //
        .unchecked()
        .reader()
        .unwrap(),
    );
    let connect_lines = read_lines_on_thread(connect_tcp.clone());

    let mut conn = connect_to_connect_tcp(&host_port);
    conn.write_all(b"hello from tcp client").unwrap();
    conn.flush().unwrap();
    let mut buf = Vec::new();
    conn.read_to_end(&mut buf).unwrap();

    // iroh selects the path in the background, so the line may follow the data
    let path_line = "dumbpipe path: direct\n";
    let (listen_found, listen_seen) =
        wait_for_line(&listen_lines, path_line, Duration::from_secs(10));
    let (connect_found, connect_seen) =
        wait_for_line(&connect_lines, path_line, Duration::from_secs(10));
    listen_tcp.kill().unwrap();
    connect_tcp.kill().unwrap();

    assert_eq!(&buf, b"hello from tcp server");
    assert_eq!(&server_thread.join().unwrap(), b"hello from tcp client");
    assert!(
        listen_found,
        "listen-tcp printed no direct path line:\n{listen_seen}"
    );
    assert!(
        connect_found,
        "connect-tcp printed no direct path line:\n{connect_seen}"
    );
}

/// An in-process endpoint whose only transport is the given relay, so each
/// connection it makes or takes has no direct path, as iroh's own
/// relay-only tests set up with `clear_ip_transports`.
fn relay_only_endpoint(rt: &tokio::runtime::Runtime, relay_url: &iroh::RelayUrl) -> iroh::Endpoint {
    rt.block_on(async {
        let relay_map = [iroh::RelayConfig::from(relay_url.clone())]
            .into_iter()
            .collect::<iroh::RelayMap>();
        let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(iroh::RelayMode::Custom(relay_map))
            .clear_ip_transports()
            .alpns(vec![dumbpipe::ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(10), endpoint.online())
            .await
            .expect("the relay-only endpoint did not connect to the local relay");
        endpoint
    })
}

/// listen-tcp and connect-tcp each print `dumbpipe path: relay` for a
/// connection that can only pass through a relay.
///
/// The tcp session runs from connect-tcp to a relay-only endpoint in the test,
/// which carries it on to listen-tcp, so neither connection has a direct path.
#[test]
fn tcp_connection_prints_relay_path_line() {
    let relay = LocalRelay::spawn();
    let relay_url = relay.url.to_string();
    let (_secret, secret_hex) = random_secret();

    let (server_addr, server_thread) = spawn_tcp_answer_server();

    let listen_tcp = Arc::new(
        duct::cmd(
            dumbpipe_bin(),
            ["listen-tcp", "--host", &server_addr, "--relay", &relay_url],
        )
        .env_remove("RUST_LOG") // disable tracing
        .env("IROH_SECRET", &secret_hex)
        .stderr_to_stdout() //
        .unchecked()
        .reader()
        .unwrap(),
    );
    let (_header, _ticket) = read_listen_ticket(&mut &*listen_tcp);
    let listen_lines = read_lines_on_thread(listen_tcp.clone());
    let listen_ticket = generate_ticket(&secret_hex, &["--relay", &relay_url]);

    // the relay-only endpoint takes connect-tcp's stream and carries it on to
    // listen-tcp, as connect-tcp and listen-tcp would with each other
    let rt = tokio::runtime::Runtime::new().unwrap();
    let bridge_endpoint = relay_only_endpoint(&rt, &relay.url);
    let bridge_ticket = EndpointTicket::new(bridge_endpoint.addr());
    let bridge = rt.spawn({
        let endpoint = bridge_endpoint.clone();
        async move {
            let from_connect = endpoint
                .accept()
                .await
                .expect("the endpoint closed before connect-tcp connected")
                .accept()
                .unwrap()
                .await
                .unwrap();
            let (mut to_client, mut from_client) = from_connect.accept_bi().await.unwrap();
            let mut handshake = [0u8; dumbpipe::HANDSHAKE.len()];
            from_client.read_exact(&mut handshake).await.unwrap();
            assert_eq!(handshake, dumbpipe::HANDSHAKE);

            let to_listen = endpoint
                .connect(listen_ticket.endpoint_addr().clone(), dumbpipe::ALPN)
                .await
                .unwrap();
            let (mut to_server, mut from_server) = to_listen.open_bi().await.unwrap();
            to_server.write_all(&dumbpipe::HANDSHAKE).await.unwrap();
            // the client keeps its side open, so this copy runs until the test ends
            tokio::spawn(async move { tokio::io::copy(&mut from_client, &mut to_server).await });
            tokio::io::copy(&mut from_server, &mut to_client)
                .await
                .unwrap();
            to_client.finish().unwrap();
            to_client.stopped().await.unwrap();
            // hand back the connections, so they stay open while the test reads the path lines
            (from_connect, to_listen)
        }
    });

    let host_port = format!("127.0.0.1:{}", random_port());
    let connect_tcp = Arc::new(
        duct::cmd(
            dumbpipe_bin(),
            [
                "connect-tcp",
                "--addr",
                &host_port,
                "--relay",
                &relay_url,
                &bridge_ticket.to_string(),
            ],
        )
        .env_remove("RUST_LOG") // disable tracing
        .stderr_to_stdout() //
        .unchecked()
        .reader()
        .unwrap(),
    );
    let connect_lines = read_lines_on_thread(connect_tcp.clone());

    let mut conn = connect_to_connect_tcp(&host_port);
    conn.write_all(b"hello from tcp client").unwrap();
    conn.flush().unwrap();
    let mut buf = Vec::new();
    conn.read_to_end(&mut buf).unwrap();
    let _connections = rt
        .block_on(async { tokio::time::timeout(Duration::from_secs(10), bridge).await })
        .expect("the relay-only endpoint did not carry the session")
        .unwrap();

    let path_line = "dumbpipe path: relay\n";
    let (listen_found, listen_seen) =
        wait_for_line(&listen_lines, path_line, Duration::from_secs(10));
    let (connect_found, connect_seen) =
        wait_for_line(&connect_lines, path_line, Duration::from_secs(10));
    listen_tcp.kill().unwrap();
    connect_tcp.kill().unwrap();
    rt.block_on(bridge_endpoint.close());

    assert_eq!(&buf, b"hello from tcp server");
    assert_eq!(&server_thread.join().unwrap(), b"hello from tcp client");
    assert!(
        listen_found,
        "listen-tcp printed no relay path line:\n{listen_seen}"
    );
    assert!(
        connect_found,
        "connect-tcp printed no relay path line:\n{connect_seen}"
    );
}

/// Integration test for Unix-domain socket tunneling.
///
/// Validates end-to-end operation between `listen-unix` and `connect-unix`:
/// - A dummy backend server echoes a reply.
/// - `listen-unix` connects to the backend and exposes a ticket.
/// - `connect-unix` consumes the ticket and exposes a new Unix socket.
/// - The test exchanges messages to assert correct data flow.
#[cfg(all(test, unix))]
mod unix_socket_tests {
    use std::{
        io::{BufRead, Read, Write},
        net::Shutdown,
        os::unix::net::{UnixListener, UnixStream},
        path::{Path, PathBuf},
        sync::{Arc, Barrier},
        time::{Duration, Instant},
    };

    use tempfile::TempDir;

    use super::*;

    /// Polls until the condition returns true or timeout is reached.
    fn wait_until<F>(timeout: Duration, mut condition: F)
    where
        F: FnMut() -> bool,
    {
        let deadline = Instant::now() + timeout;
        while !condition() {
            if Instant::now() >= deadline {
                panic!("timeout waiting for condition");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// Waits until a filesystem path exists.
    fn wait_for_path<P: AsRef<Path>>(path: P, timeout: Duration) {
        let p = path.as_ref().to_path_buf();
        wait_until(timeout, move || p.exists());
    }

    /// Generate a temp directory with a Unix socket path
    fn temp_socket_path() -> (TempDir, PathBuf) {
        let temp_dir = tempfile::tempdir().unwrap();
        let socket_path = temp_dir.path().join("test.sock");
        (temp_dir, socket_path)
    }

    /// Helper to drain stderr from a process in a background thread
    fn drain_stderr(
        stderr: std::process::ChildStderr,
        prefix: &'static str,
    ) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            let reader = std::io::BufReader::new(stderr);
            for line in reader.lines().map_while(Result::ok) {
                eprintln!("[{prefix}] {line}");
            }
        })
    }

    /// A dummy unix server that accepts multiple connections and handles them properly.
    fn dummy_unix_server(
        socket_path: PathBuf,
        barrier: Arc<Barrier>,
    ) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            let _ = std::fs::remove_file(&socket_path);
            let listener = UnixListener::bind(&socket_path).unwrap();
            barrier.wait();
            // Accept connections in a loop
            for stream in listener.incoming() {
                if let Ok(mut stream) = stream {
                    // Handle each connection in a new thread
                    std::thread::spawn(move || {
                        let mut buf = vec![0; 1024];
                        // Block here waiting for data from the client via the proxy
                        if let Ok(n) = stream.read(&mut buf) {
                            if n > 0 {
                                // once we get data, write a response
                                if stream.write_all(b"hello from unix").is_ok() {
                                    // cleanly shutdown the write side
                                    stream.shutdown(Shutdown::Write).ok();
                                }
                            }
                        }
                        // now drain the read side to allow the client to close gracefully
                        while stream.read(&mut buf).unwrap_or(0) > 0 {}
                    });
                } else {
                    break;
                }
            }
        })
    }

    #[test]
    fn unix_socket_roundtrip() {
        // Create temp socket paths for the backend and the client-facing side.
        let (_tmp_dir, backend_sock) = temp_socket_path();
        let client_sock = backend_sock.with_extension("client");

        // Barrier to sync backend server readiness.
        let barrier = Arc::new(Barrier::new(2));

        // Spawn a dummy backend server.
        let _backend_thread = dummy_unix_server(backend_sock.clone(), barrier.clone());

        // Wait for the backend to be ready.
        barrier.wait();

        // Actively probe the backend server to ensure it's accepting connections.
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if UnixStream::connect(&backend_sock).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if UnixStream::connect(&backend_sock).is_err() {
            panic!("backend server not connectable after 5s");
        }

        // Launch listen-unix targeting the backend.
        let mut listen_proc = std::process::Command::new(dumbpipe_bin())
            .args([
                "listen-unix",
                "--socket-path",
                backend_sock.to_str().unwrap(),
            ])
            .env_remove("RUST_LOG")
            .stdout(std::process::Stdio::null()) // We don't need stdout
            .stderr(std::process::Stdio::piped()) // We must read stderr
            .spawn()
            .expect("spawn listen-unix");

        // Extract the ticket from the stderr output.
        let listen_stderr = listen_proc.stderr.take().unwrap();
        let mut ticket = String::new();
        let mut stderr_reader = std::io::BufReader::new(listen_stderr);
        for line in stderr_reader.by_ref().lines() {
            let line = line.unwrap();
            eprintln!("[listen-unix-stderr] {line}");
            if line.contains("connect-unix") {
                ticket = line.split_whitespace().last().unwrap().to_owned();
                break;
            }
        }
        assert!(!ticket.is_empty(), "Failed to get ticket");

        // Continue draining listen-unix stderr using helper
        let listen_stderr_thread = std::thread::spawn(move || {
            for line in stderr_reader.lines().map_while(Result::ok) {
                eprintln!("[listen-unix-stderr] {line}");
            }
        });

        // Launch connect-unix, exposing the client socket.
        let mut connect_proc = std::process::Command::new(dumbpipe_bin())
            .args([
                "connect-unix",
                "--socket-path",
                client_sock.to_str().unwrap(),
                &ticket,
            ])
            .env_remove("RUST_LOG")
            .stdout(std::process::Stdio::null()) // We don't need stdout
            .stderr(std::process::Stdio::piped()) // We must read stderr
            .spawn()
            .expect("spawn connect-unix");

        // Drain the stderr of the connect process using helper
        let connect_stderr = connect_proc.stderr.take().unwrap();
        let connect_stderr_thread = drain_stderr(connect_stderr, "connect-unix-stderr");

        // Wait for connect-unix to create its socket.
        wait_for_path(&client_sock, Duration::from_secs(5));

        // Perform the end-to-end exchange.
        let mut client = UnixStream::connect(&client_sock).expect("connect to client socket");
        client
            .write_all(b"hello from client")
            .expect("client write");

        // Don't shutdown write immediately - let the backend respond first
        let mut reply = Vec::new();
        client.read_to_end(&mut reply).expect("client read");
        assert_eq!(&reply, b"hello from unix");

        // Clean up child processes.
        listen_proc.kill().ok();
        listen_proc.wait().ok();
        connect_proc.kill().ok();
        connect_proc.wait().ok();
        listen_stderr_thread.join().ok();
        connect_stderr_thread.join().ok();
    }
}

/// Tracing output must go to stderr, since stdout carries the pipe data.
#[test]
fn logs_go_to_stderr() {
    use std::{
        io::{BufRead, BufReader, Seek},
        process::{Command, Stdio},
    };

    // stdout goes to a file rather than a pipe, if any std output exists.
    let mut stdout_file = tempfile::tempfile().unwrap();
    let mut listen = Command::new(dumbpipe_bin())
        .arg("listen")
        // set log level to trace so we ensure we get log output
        .env("RUST_LOG", "trace")
        .stdin(Stdio::null())
        .stdout(stdout_file.try_clone().unwrap())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    // loop stderr text until the ticket is printed as a sanity check showing
    // we have listened for long enough to generated logs
    let mut stderr = BufReader::new(listen.stderr.take().unwrap());
    let mut stderr_text = String::new();
    loop {
        let mut line = String::new();
        if stderr.read_line(&mut line).unwrap() == 0 {
            panic!("listen exited before printing a ticket:\n{stderr_text}");
        }
        stderr_text.push_str(&line);
        if line.starts_with("dumbpipe connect") {
            break;
        }
    }

    listen.kill().unwrap();
    listen.wait().unwrap();

    let mut stdout = Vec::new();
    stdout_file.rewind().unwrap();
    stdout_file.read_to_end(&mut stdout).unwrap();
    // only show the start of stdout on failure, trace output is very long
    let stdout = String::from_utf8_lossy(&stdout);
    let head: Vec<&str> = stdout.lines().take(5).collect();
    assert!(
        stdout.is_empty(),
        "stdout should be empty, got {} lines, starting with:\n{}",
        stdout.lines().count(),
        head.join("\n")
    );
    assert!(
        stderr_text.contains("TRACE") || stderr_text.contains("DEBUG"),
        "expected tracing output on stderr"
    );
}
