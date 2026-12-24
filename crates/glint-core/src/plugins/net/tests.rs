use super::super::given::Kind;
use super::*;
use crate::host::async_runtime::block_on;
use crate::testing::Scratch;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection};
use std::io::{BufRead as _, BufReader, Read, Write as _};
use std::net::TcpListener;
use std::sync::mpsc;

/// A server on this PC that gives the first request the first of its answers, and so on.
struct Server {
    address: String,
    heard: mpsc::Receiver<Heard>,
}

/// A request as a server got it.
#[derive(Debug, Default)]
struct Heard {
    /// `GET /a HTTP/1.1`.
    line: String,
    /// The names in lower case.
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Server {
    /// `answers` are whole but for the end of the connection, which each says itself.
    fn new(answers: &[&[u8]]) -> Self {
        Self::with(answers, None)
    }

    /// One with HTTPS, whose certificate nobody issued: it made that itself.
    fn self_made(answers: &[&[u8]]) -> Self {
        crate::tools::install_tls_provider();
        let certificate = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/device/certificate.der"
        ));
        let key = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/device/pkcs8.der"
        ));
        let config = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(&certificate[..])],
                PrivatePkcs8KeyDer::from(&key[..]).into(),
            )
            .unwrap();
        Self::with(answers, Some(Arc::new(config)))
    }

    fn with(answers: &[&[u8]], secure: Option<Arc<ServerConfig>>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let scheme = if secure.is_some() { "https" } else { "http" };
        let address = format!("{scheme}://{}", listener.local_addr().unwrap());
        let answers: Vec<Vec<u8>> = answers.iter().map(|answer| answer.to_vec()).collect();
        let (sends, heard) = mpsc::channel();
        std::thread::spawn(move || {
            for answer in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let Some(config) = &secure else {
                    sends.send(Heard::from(&mut stream)).unwrap();
                    stream.write_all(&answer).unwrap();
                    continue;
                };
                let mut connection = ServerConnection::new(config.clone()).unwrap();
                // Who doesn't take the certificate goes again.
                if connection.complete_io(&mut stream).is_ok() {
                    let mut stream = rustls::Stream::new(&mut connection, &mut stream);
                    sends.send(Heard::from(&mut stream)).unwrap();
                    stream.write_all(&answer).unwrap();
                }
            }
        });
        Self { address, heard }
    }

    fn heard(&self) -> Heard {
        self.heard.recv_timeout(Duration::from_secs(60)).expect("a request")
    }
}

impl Heard {
    fn from(stream: &mut impl Read) -> Self {
        let mut stream = BufReader::new(stream);
        let mut line = || {
            let mut line = Vec::new();
            stream.read_until(b'\n', &mut line).unwrap();
            let line: String = line.into_iter().map(char::from).collect();
            line.trim_end().to_owned()
        };
        let mut heard = Self {
            line: line(),
            ..Self::default()
        };
        loop {
            let line = line();
            let Some((name, value)) = line.split_once(": ") else {
                break;
            };
            heard.headers.push((name.to_lowercase(), value.to_owned()));
        }
        let mut read = |length: u64| {
            let mut bytes = Vec::new();
            stream.by_ref().take(length).read_to_end(&mut bytes).unwrap();
            bytes
        };
        if let Some(length) = heard.header("content-length") {
            heard.body = read(length.parse().unwrap());
        } else if heard.header("transfer-encoding") == Some("chunked") {
            loop {
                let mut length = String::new();
                while !length.ends_with("\r\n") {
                    length.push(char::from(read(1)[0]));
                }
                let length = u64::from_str_radix(length.trim_end(), 16).unwrap();
                let piece = read(length + 2);
                heard.body.extend_from_slice(&piece[..piece.len() - 2]);
                if length == 0 {
                    break;
                }
            }
        }
        heard
    }

    fn header(&self, name: &str) -> Option<&str> {
        let mut headers = self.headers.iter();
        headers.find(|(one, _)| one == name).map(|(_, value)| value.as_str())
    }
}

/// What a plugin asks for that may `reach` this and was given these `servers`.
fn net(scratch: &Scratch, reach: Vec<Reach>, servers: &[&str]) -> Arc<Net> {
    let record = Record::at(scratch.path().join("given.json"));
    for server in servers {
        record.add(Kind::Server, server).unwrap();
    }
    let may = Permission {
        grants: reach.into_iter().map(Grant::Reach).collect(),
        reason: "To test".into(),
    };
    Arc::new(Net::new(&[may], Arc::new(record)))
}

fn request(method: &str, url: &str) -> Request {
    Request {
        url: url.into(),
        method: method.into(),
        redirect: Redirect::Follow,
        headers: Vec::new(),
        length: None,
        body: false,
    }
}

/// The head of the answer to `request`, which has this `body`, and what is in it.
///
/// # Errors
///
/// Why there is none.
fn fetch(net: &Arc<Net>, request: &Request, body: &[&[u8]]) -> Result<(serde_json::Value, Vec<u8>), Failure> {
    let exchange = net.send(request)?;
    block_on(async {
        for piece in body {
            exchange.write(Arc::from(*piece)).await;
        }
        exchange.end();
        let (head, _) = exchange.answer().await?;
        let mut all = Vec::new();
        loop {
            let bytes = exchange.read().await?;
            if bytes.is_empty() {
                return Ok((head, all));
            }
            all.extend(bytes);
        }
    })
}

#[test]
fn only_named_computers_and_added_servers_are_reached() {
    let scratch = Scratch::new("net-lets");
    let lets = |net: &Net, url: &str| net.lets(&Url::parse(url).unwrap()).is_ok();
    let named = net(
        &scratch,
        vec![Reach::Host("api.example.com".into())],
        &["http://nas:8080"],
    );
    assert!(lets(&named, "https://api.example.com/a?b") && lets(&named, "https://API.example.com:8443"));
    for other in [
        "http://api.example.com",
        "https://example.com",
        "https://api.example.com.example.net",
        "https://api.example.com@example.net",
        "http://nas:8080",
        "file:///C:/a",
    ] {
        assert!(!lets(&named, other), "{other}");
    }
    assert!(!named.takes_servers());
    let added = net(&scratch, vec![Reach::Added], &[]);
    assert!(added.takes_servers() && lets(&added, "http://nas:8080/a") && lets(&added, "http://NAS:8080"));
    for other in ["https://nas:8080", "http://nas", "https://api.example.com"] {
        assert!(!lets(&added, other), "{other}");
    }
}

#[test]
fn devices_nearby_are_for_a_plugin_that_may_reach_them() {
    let scratch = Scratch::new("net-nearby");
    let lets = |net: &Net, url: &str| net.lets(&Url::parse(url).unwrap()).is_ok();
    let nearby = net(&scratch, vec![Reach::Nearby], &[]);
    assert!(lets(&nearby, "http://192.168.1.7:53317/a") && lets(&nearby, "https://10.0.0.2"));
    for other in [
        "http://93.184.216.34",
        "https://example.com",
        "http://nas",
        "ftp://192.168.1.7",
    ] {
        assert!(!lets(&nearby, other), "{other}");
    }
    let others = net(&scratch, vec![Reach::Added, Reach::Host("api.example.com".into())], &[]);
    assert!(!lets(&others, "http://192.168.1.7:53317"));
    assert!(matches!(block_on(others.devices(9)), Err(Failure::Refused(_))));

    // Each test has one: this PC stands for it.
    let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello";
    let device = Server::new(&[answer]);
    let (head, body) = fetch(&nearby, &request("GET", &device.address), &[]).expect("it answers");
    assert_eq!((head["status"].as_u64(), &*body), (Some(200), &b"hello"[..]));
}

#[test]
fn a_device_nearby_has_a_certificate_of_its_own_make() {
    let scratch = Scratch::new("net-nearby-secure");
    let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello";
    let device = Server::self_made(&[answer, answer]);
    let nearby = net(&scratch, vec![Reach::Nearby], &[]);
    let (_, body) = fetch(&nearby, &request("GET", &device.address), &[]).expect("it answers");
    assert_eq!(&*body, b"hello");
    // One that the person added has to prove who it is, though it is nearby too.
    let added = net(&scratch, vec![Reach::Nearby, Reach::Added], &[&device.address]);
    match fetch(&added, &request("GET", &device.address), &[]) {
        Err(Failure::Said(why)) => assert!(why.contains("certificate"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_address_of_a_server_ends_where_its_files_begin() {
    let plain = |address| server(address).ok();
    assert_eq!(
        plain("https://Files.example.com:443/a/b?c").as_deref(),
        Some("https://files.example.com")
    );
    assert_eq!(plain("http://ann@nas:8080").as_deref(), Some("http://nas:8080"));
    for other in ["nas", "ftp://nas", "file:///C:/a", "https://"] {
        assert_eq!(plain(other), None, "{other}");
    }
}

#[test]
fn a_request_and_its_answer_are_whole() {
    let answer = b"HTTP/1.1 206 Partial Content\r\nX-Name: \xE4\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello";
    let (scratch, server) = (Scratch::new("net-get"), Server::new(&[answer]));
    let net = net(&scratch, vec![Reach::Added], &[&server.address]);
    let url = format!("{}/a%20b?c", server.address);
    let mut asked = request("GET", &url);
    let header = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    asked.headers = vec![
        header("X-Ask", "\u{FC}"),
        header("Host", "example.com"),
        header("Range", "bytes=0-4"),
    ];
    let (head, body) = fetch(&net, &asked, &[]).expect("it answers");
    assert_eq!(
        (&head["status"], &head["statusText"], &head["url"]),
        (&json!(206), &json!("Partial Content"), &json!(url))
    );
    assert!(
        head["headers"]
            .as_array()
            .unwrap()
            .contains(&json!(["x-name", "\u{E4}"]))
    );
    assert_eq!(body, b"hello");
    let got = server.heard();
    assert_eq!(got.line, "GET /a%20b?c HTTP/1.1");
    assert_eq!(
        (got.header("x-ask"), got.header("range")),
        (Some("\u{FC}"), Some("bytes=0-4"))
    );
    assert_ne!(got.header("host"), Some("example.com"));
    assert_eq!(
        (got.header("content-length"), got.header("transfer-encoding")),
        (None, None)
    );
    let odd = |name: &str, value: &str| {
        let mut asked = request("GET", &url);
        asked.headers = vec![header(name, value)];
        net.send(&asked).map(drop)
    };
    for (name, value) in [("a b", ""), ("a", "b\r\nc: d"), ("a", "\u{416}")] {
        assert!(matches!(odd(name, value), Err(Failure::Broken(_))), "{name}: {value}");
    }
}

#[test]
fn what_is_sent_has_its_length_when_the_code_knows_it() {
    let done: &[u8] = b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n";
    let (scratch, server) = (Scratch::new("net-post"), Server::new(&[done; 4]));
    let net = net(&scratch, vec![Reach::Added], &[&server.address]);
    for length in [Some(10), None] {
        let asked = Request {
            length,
            body: true,
            ..request("POST", &server.address)
        };
        let (head, body) = fetch(&net, &asked, &[b"hello", b"there"]).expect("it answers");
        assert_eq!((&head["status"], body.len()), (&json!(204), 0));
        let got = server.heard();
        assert_eq!(got.body, b"hellothere");
        assert_eq!(got.header("content-length"), length.map(|_| "10"));
    }
    for (method, length) in [("PUT", Some("0")), ("DELETE", None)] {
        fetch(&net, &request(method, &server.address), &[]).expect("it answers");
        assert_eq!(server.heard().header("content-length"), length, "{method}");
    }
}

#[test]
fn an_answer_can_lead_on() {
    let on = |status: &str, to: &str| {
        format!("HTTP/1.1 {status}\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
    };
    let done = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK".to_owned();
    let answers = [
        on("302 Found", "/b"),
        done.clone(),
        on("302 Found", "/c"),
        done,
        on("307 Temporary Redirect", "/d"),
        on("302 Found", "/e"),
        on("302 Found", "/f"),
        on("302 Found", "http://127.0.0.1:1/"),
    ];
    let answers: Vec<&[u8]> = answers.iter().map(String::as_bytes).collect();
    let (scratch, server) = (Scratch::new("net-on"), Server::new(&answers));
    let net = net(&scratch, vec![Reach::Added], &[&server.address]);
    let url = format!("{}/a", server.address);
    let (head, body) = fetch(&net, &request("GET", &url), &[]).expect("it answers");
    assert_eq!(
        (&head["url"], &*body),
        (&json!(format!("{}/b", server.address)), &b"OK"[..])
    );
    assert_eq!(
        (&*server.heard().line, &*server.heard().line),
        ("GET /a HTTP/1.1", "GET /b HTTP/1.1")
    );

    let post = |method: &str| Request {
        length: Some(1),
        body: true,
        headers: vec![("Content-Type".into(), "text/plain".into())],
        ..request(method, &url)
    };
    let (head, _) = fetch(&net, &post("POST"), &[b"x"]).expect("it answers");
    assert_eq!(head["status"], 200);
    assert_eq!(server.heard().header("content-type"), Some("text/plain"));
    let again = server.heard();
    assert_eq!((&*again.line, again.header("content-type")), ("GET /c HTTP/1.1", None));
    assert!(matches!(fetch(&net, &post("PUT"), &[b"x"]), Err(Failure::Broken(_))));

    let with = |redirect| Request {
        redirect,
        ..request("GET", &url)
    };
    let (head, _) = fetch(&net, &with(Redirect::Manual), &[]).expect("it answers");
    assert_eq!((&head["status"], &head["url"]), (&json!(302), &json!(url)));
    assert!(matches!(
        fetch(&net, &with(Redirect::Error), &[]),
        Err(Failure::Broken(_))
    ));
    // A server that may be reached can't lead to one that may not.
    let elsewhere = fetch(&net, &with(Redirect::Follow), &[]);
    assert!(matches!(elsewhere, Err(Failure::Refused(_))), "{elsewhere:?}");
}

#[test]
fn a_key_for_one_server_is_for_no_other() {
    let url = |text: &str| Url::parse(text).unwrap();
    let mut asked = Asked {
        url: url("https://a.example.com/x"),
        method: Method::GET,
        headers: headers(
            &[("Authorization".into(), "key".into()), ("Accept".into(), "a/b".into())],
            None,
        )
        .unwrap(),
        body: None,
    };
    asked
        .goes_on(url("https://a.example.com/y"), StatusCode::FOUND, false)
        .unwrap();
    assert!(asked.headers.contains_key(header::AUTHORIZATION));
    asked
        .goes_on(url("https://b.example.com/y"), StatusCode::FOUND, false)
        .unwrap();
    assert!(!asked.headers.contains_key(header::AUTHORIZATION) && asked.headers.contains_key(header::ACCEPT));
}

#[test]
fn a_request_that_nobody_wants_ends() {
    let scratch = Scratch::new("net-over");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let net = net(&scratch, vec![Reach::Added], &[&address]);
    let exchange = net.send(&request("GET", &address)).expect("it is sent");
    let (mut stream, _) = listener.accept().unwrap();
    Heard::from(&mut stream);
    drop(exchange);
    // There is nothing more to come, and nobody at the other end.
    let left = stream.read(&mut [0; 16]);
    assert!(matches!(left, Ok(0) | Err(_)), "{left:?}");
}

#[test]
fn what_keeps_a_server_away_is_said() {
    let certificate = |why| {
        let error = io::Error::other(rustls::Error::InvalidCertificate(why));
        words(&io::Error::other(error))
    };
    assert_eq!(certificate(CertificateError::Expired), "Its certificate has expired.");
    let unknown = certificate(CertificateError::UnknownIssuer);
    assert!(
        unknown.starts_with("Windows doesn't know who issued its certificate."),
        "{unknown}"
    );
    assert_eq!(
        certificate(CertificateError::BadSignature),
        "Its certificate isn't valid."
    );
    let other = rustls::Error::InvalidMessage(rustls::InvalidMessage::InvalidContentType);
    assert_eq!(words(&io::Error::other(other)), "There is no https at this address.");
    let blocked = io::Error::from_raw_os_error(NOT_ALLOWED);
    assert_eq!(words(&blocked), "A firewall doesn't let Glint through.");
    let reset = io::Error::from_raw_os_error(10054);
    assert_eq!(words(&reset), file_error(&reset));
}

/// As it comes from a real server, through all that lies between.
#[test]
fn a_server_without_https_is_said_to_have_none() {
    let scratch = Scratch::new("net-plain");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("https://{}", listener.local_addr().unwrap());
    let answers = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0; 1024]);
        let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    });
    let net = net(&scratch, vec![Reach::Added], &[&url]);
    match fetch(&net, &request("GET", &url), &[]) {
        Err(Failure::Said(why)) => assert!(why.ends_with(": There is no https at this address."), "{why}"),
        other => panic!("{other:?}"),
    }
    answers.join().unwrap();
}

#[test]
fn who_cannot_be_reached_is_named() {
    let scratch = Scratch::new("net-gone");
    let address = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let url = format!("http://{address}");
    let net = net(&scratch, vec![Reach::Added], &[&url]);
    match fetch(&net, &request("GET", &url), &[]) {
        Err(Failure::Said(why)) => assert!(why.starts_with(&format!("{address} can't be reached: ")), "{why}"),
        other => panic!("{other:?}"),
    }
    let cut_off = b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\nhalf";
    let server = Server::new(&[cut_off]);
    let net = self::net(&scratch, vec![Reach::Added], &[&server.address]);
    match fetch(&net, &request("GET", &server.address), &[]) {
        Err(Failure::Said(why)) => assert!(why.contains("broke off"), "{why}"),
        other => panic!("{other:?}"),
    }
}
