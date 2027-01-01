//! One question and one answer over a pair of pipes, and the whole way through
//! them: a device that wants a login, asked by a real caller.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use common::{PASSWORD, USER, message, recorded, start};
use nocturne_onvif::http::{MAX_HEAD, exchange};
use nocturne_onvif::{
    Address, Args, Body, Call, Device, Failure, Fill, NoAnswer, Now, Op, Purpose, Reached, Reply,
    Request, Sign, Token, Word, question, xml,
};
use nocturne_transport::digest::{Basic, Login, SignIn};
use pretty_assertions::assert_eq;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, duplex};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{TlsAcceptor, TlsConnector};

fn hostname() -> (Request, Body) {
    let request = question(
        Op::SetHostname,
        &Args::none().with("text", "gate-3"),
        Purpose::Change,
        None,
    )
    .unwrap();
    let body = request
        .bytes(&Fill {
            secret: &|_| None,
            now: start(),
            message: [7; 16],
        })
        .unwrap();
    (request, body)
}

fn to() -> Address {
    Address::read("http://192.0.2.14:8080/onvif/device_service").unwrap()
}

/// Reads one question with the length it says it has.
async fn take(io: &mut (impl AsyncRead + Unpin)) -> Option<(String, String)> {
    let mut all = Vec::new();
    let mut byte = [0u8; 1];
    while !all.ends_with(b"\r\n\r\n") {
        if io.read(&mut byte).await.ok()? == 0 {
            return None;
        }
        all.push(byte[0]);
    }
    let head = String::from_utf8(all).unwrap();
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("Content-Length: "))
        .unwrap();
    let mut body = vec![0; length.parse().unwrap()];
    io.read_exact(&mut body).await.ok()?;
    Some((head, String::from_utf8(body).unwrap()))
}

/// A device that says this, in pieces of this size, and closes.
async fn said(answer: &[u8], piece: usize) -> Result<Reply, NoAnswer> {
    let (mut ours, mut theirs) = duplex(64 * 1024);
    let answer = answer.to_vec();
    let device = tokio::spawn(async move {
        take(&mut theirs).await;
        for piece in answer.chunks(piece) {
            if theirs.write_all(piece).await.is_err() {
                return;
            }
        }
    });
    let (request, body) = hostname();
    let reply = exchange(&mut ours, &to(), &request, &body, &[]).await;
    drop(ours);
    device.await.unwrap();
    reply
}

#[tokio::test]
async fn a_question_goes_out_once_with_its_length() {
    let (mut ours, mut theirs) = duplex(64 * 1024);
    let (request, body) = hostname();
    let header: &[(&str, &[u8])] = &[("Authorization", b"Digest \xC3\xBC")];
    let (to, (head, sent)) = (to(), {
        let asking = async {
            let _ = exchange(
                &mut ours,
                &to(),
                &request,
                &body,
                &[("Authorization", b"Digest x")],
            )
            .await;
        };
        let answering = async {
            let asked = take(&mut theirs).await.unwrap();
            theirs
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
            asked
        };
        tokio::join!(asking, answering).1
    });
    assert_eq!(
        head,
        format!(
            "POST /onvif/device_service HTTP/1.1\r\nHost: 192.0.2.14:8080\r\nUser-Agent: Nocturne\r\n\
             Content-Type: application/soap+xml; charset=utf-8; action=\"http://www.onvif.org/ver10/device/wsdl/SetHostname\"\r\n\
             Content-Length: {}\r\nAuthorization: Digest x\r\nConnection: close\r\n\r\n",
            body.as_bytes().len()
        )
    );
    assert_eq!(sent.as_bytes(), body.as_bytes());

    // A name that is not plain goes as the bytes it is.
    let (mut ours, _theirs) = duplex(64 * 1024);
    let asking = exchange(&mut ours, &to, &request, &body, header);
    assert!(
        tokio::time::timeout(Duration::from_millis(20), asking)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn an_answer_ends_by_its_length_in_chunks_or_when_the_device_closes() {
    let answers: [(&str, &[u8]); 5] = [
        ("by length", b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\nhello worldand more"),
        ("by closing", b"HTTP/1.0 200\r\nServer: x\r\n\r\nhello world"),
        ("in chunks", b"HTTP/1.1 200 OK\r\ntransfer-encoding: Chunked\r\n\r\n5;x=y\r\nhello\r\n006\r\n world\r\n0\r\nT: x\r\n\r\n"),
        ("bare line feeds", b"HTTP/1.1 200 OK\nContent-Length:11\n\nhello world"),
        ("after a word to wait", b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\nhello world"),
    ];
    for (how, answer) in answers {
        // However it is cut on its way.
        for piece in [1, 2, 3, 7, 4096] {
            let reply = said(answer, piece)
                .await
                .unwrap_or_else(|why| panic!("{how}, {piece}: {why}"));
            assert_eq!(
                (reply.status, reply.body.as_slice()),
                (200, &b"hello world"[..]),
                "{how}, {piece}"
            );
        }
    }
    let reply = said(
        b"HTTP/1.1 401 No\r\nWWW-Authenticate: Digest realm=\"a\"\r\nwww-authenticate: Basic realm=\"b\"\r\nLocation: /x\r\nContent-Length: 0\r\n\r\n",
        4096,
    )
    .await
    .unwrap();
    assert_eq!(
        reply.challenges,
        ["Digest realm=\"a\"", "Basic realm=\"b\""]
    );
    assert_eq!(reply.location.as_deref(), Some("/x"));
}

/// What broke off is not what was said: half an answer to a change would read
/// as a refusal or as a yes.
#[tokio::test]
async fn half_an_answer_is_no_answer() {
    let cut: [(&[u8], NoAnswer); 6] = [
        (b"", NoAnswer::Closed),
        (b"HTTP/1.1 200 OK\r\nContent-", NoAnswer::BrokenOff),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\nhello",
            NoAnswer::BrokenOff,
        ),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhel",
            NoAnswer::BrokenOff,
        ),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n",
            NoAnswer::BrokenOff,
        ),
        (b"HTTP/1.1 100 Continue\r\n\r\n", NoAnswer::Closed),
    ];
    for (answer, expected) in cut {
        let text = String::from_utf8_lossy(answer).into_owned();
        assert_eq!(said(answer, 4096).await.unwrap_err(), expected, "{text}");
    }
    for garbled in [
        &b"SSH-2.0-dropbear\r\n\r\n"[..],
        b"HTTP/1.1 999 x\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nhello\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nfffffffffffffffffff\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: 99999999999\r\n\r\n",
    ] {
        let why = said(garbled, 4096).await.unwrap_err();
        assert!(matches!(why, NoAnswer::Garbled(_)), "{why}");
        assert!(!why.is_unheard(), "it may have been done all the same");
    }
}

/// The head of a 401 says all there is to know about a login. Taken for a
/// broken line, a refused password would be tried again, until the camera locks
/// the account.
#[tokio::test]
async fn a_refusal_whose_page_breaks_off_is_a_refusal_all_the_same() {
    for rest in [
        "Content-Length: 500\r\n\r\n<html",
        "Content-Length: 99999999999\r\n\r\n",
        "Transfer-Encoding: chunked\r\n\r\nzz\r\n",
    ] {
        let answer = format!("HTTP/1.1 401 No\r\nWWW-Authenticate: Digest realm=\"a\"\r\n{rest}");
        let reply = said(answer.as_bytes(), 4096).await.unwrap();
        assert_eq!(reply.status, 401, "{rest}");
        assert_eq!(reply.challenges, ["Digest realm=\"a\""]);
    }
}

/// A device that talks and never ends.
#[tokio::test]
async fn an_endless_answer_is_given_up() {
    for (begin, again) in [
        ("HTTP/1.1 200 OK\r\n", "X-Cookie: 0123456789abcdef\r\n"),
        ("HTTP/1.1 200 OK\r\n\r\n", "0123456789abcdef"),
        (
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            "10\r\n0123456789abcdef\r\n",
        ),
        (
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            "0000000000000000",
        ),
        ("", "HTTP/1.1 100 Continue\r\n\r\n"),
    ] {
        let (mut ours, mut theirs) = duplex(64 * 1024);
        let device = tokio::spawn(async move {
            take(&mut theirs).await;
            theirs.write_all(begin.as_bytes()).await.unwrap();
            let block = again.repeat(1000);
            let mut sent = 0;
            while theirs.write_all(block.as_bytes()).await.is_ok() {
                sent += block.len();
            }
            sent
        });
        let (request, body) = hostname();
        let reply = exchange(&mut ours, &to(), &request, &body, &[]).await;
        assert!(matches!(reply, Err(NoAnswer::Garbled(_))), "{begin}{again}");
        drop(ours);
        let sent = device.await.unwrap();
        assert!(
            sent < 4 * xml::MAX_BYTES + MAX_HEAD,
            "{begin}{again}: {sent}"
        );
    }
}

/// A path the device named, or a login with a line break, would write headers
/// of somebody's choice into our question.
#[tokio::test]
async fn nothing_of_a_strangers_choice_gets_into_the_head() {
    let (request, body) = hostname();
    for (path, headers) in [
        ("http://192.0.2.14/a b", vec![]),
        ("http://192.0.2.14/a\r\nX-Own: 1", vec![]),
        (
            "http://192.0.2.14/x",
            vec![("Authorization", &b"a\r\nX-Own: 1"[..])],
        ),
        ("http://192.0.2.14/x", vec![("X Own", &b"a"[..])]),
        ("http://192.0.2.14/x", vec![("X-Own\r\n", &b"a"[..])]),
    ] {
        // An address like that may not even be read.
        let Some(to) = Address::read(path) else {
            continue;
        };
        let (mut ours, mut theirs) = duplex(1024);
        // Nobody answers here: what was sent after all would wait for ever.
        let why = tokio::time::timeout(
            Duration::from_secs(5),
            exchange(&mut ours, &to, &request, &body, &headers),
        )
        .await
        .unwrap_or_else(|_| panic!("{path} was sent"))
        .unwrap_err();
        assert!(why.is_unheard(), "{path}: {why}");
        drop(ours);
        let mut heard = Vec::new();
        theirs.read_to_end(&mut heard).await.unwrap();
        assert!(heard.is_empty(), "{path}");
    }
}

/// What a caller has to be: a pipe for every question, the digest of
/// `nocturne-transport`, and a clock.
struct Caller {
    sign_in: tokio::sync::Mutex<SignIn>,
    password: String,
    device: Arc<Mutex<Vec<String>>>,
    /// A port of this computer behind which the device speaks TLS, and what
    /// its certificate is checked with. Else it is at the end of a pipe.
    socket: Option<(u16, TlsConnector)>,
}

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

fn md5(text: &str) -> String {
    use md5::Digest;
    hex::encode(md5::Md5::digest(text.as_bytes()))
}

/// Works out the digest by the letter of the standard, on the device's side.
fn is_signed(head: &str, password: &str) -> bool {
    let Some(line) = head
        .lines()
        .find_map(|l| l.strip_prefix("Authorization: Digest "))
    else {
        return false;
    };
    let part = |name: &str| {
        let quoted = format!("{name}=\"");
        if let Some(at) = line.find(&quoted) {
            let rest = &line[at + quoted.len()..];
            return rest[..rest.find('"').unwrap()].to_owned();
        }
        let at = line.find(&format!("{name}=")).unwrap() + name.len() + 1;
        line[at..].split(',').next().unwrap().trim().to_owned()
    };
    let secret = md5(&format!("{USER}:cam:{password}"));
    let what = md5(&format!("POST:{}", part("uri")));
    let expected = md5(&format!(
        "{secret}:{}:{}:{}:auth:{what}",
        part("nonce"),
        part("nc"),
        part("cnonce")
    ));
    head.starts_with(&format!("POST {} ", part("uri"))) && part("response") == expected
}

async fn device(mut io: impl AsyncRead + AsyncWrite + Unpin, seen: Arc<Mutex<Vec<String>>>) {
    let Some((head, body)) = take(&mut io).await else {
        return;
    };
    let named =
        |name: &str| body.contains(&format!("{name}>")) || body.contains(&format!("{name}/>"));
    let (status, answer) = if named(":GetSystemDateAndTime") {
        (200, recorded("bosch_autodome_clock"))
    } else if !is_signed(&head, PASSWORD) {
        (401, Vec::new())
    } else if named(":GetDeviceInformation") {
        (200, recorded("bosch_autodome_information"))
    } else if named(":SetHostname") {
        (200, message("<tds:SetHostnameResponse/>"))
    } else {
        (400, recorded("not_implemented"))
    };
    let signed = if head.contains("Authorization") {
        " signed"
    } else {
        ""
    };
    seen.lock().unwrap().push(format!("{status}{signed}"));
    let head = format!(
        "HTTP/1.1 {status} x\r\nWWW-Authenticate: Digest realm=\"cam\", qop=\"auth\", nonce=\"0a1b\"\r\n\
         Content-Length: {}\r\n\r\n",
        answer.len()
    );
    let _ = io.write_all(head.as_bytes()).await;
    let _ = io.write_all(&answer).await;
    // Over TLS this is also what sends the last of it on its way.
    let _ = io.shutdown().await;
}

#[async_trait]
impl Call for Caller {
    fn reached(&self) -> Reached {
        match &self.socket {
            Some((port, _)) => Reached::new(true, "127.0.0.1", *port),
            None => Reached::new(false, "192.168.2.57", 80),
        }
    }

    fn now(&self) -> Now {
        Now {
            utc: start(),
            steady: Duration::from_secs(1),
        }
    }

    async fn call(&self, to: &Address, ask: &Request) -> Result<Reply, NoAnswer> {
        let mut ours: Box<dyn Io> = match &self.socket {
            Some((_, tls)) => {
                assert_eq!((to.scheme(), to.host()), ("https", "127.0.0.1"));
                let socket = TcpStream::connect((to.host(), to.port())).await.unwrap();
                let name = to.host().to_owned().try_into().unwrap();
                Box::new(tls.connect(name, socket).await.unwrap())
            }
            None => {
                let (ours, theirs) = duplex(64 * 1024);
                tokio::spawn(device(theirs, self.device.clone()));
                Box::new(ours)
            }
        };
        let body = ask.bytes(&Fill {
            secret: &|_| None,
            now: start(),
            message: [1; 16],
        })?;
        let mut sign_in = self.sign_in.lock().await;
        let line = match ask.sign() {
            Sign::Http => sign_in
                .sign("POST", to.path())
                .map_err(|_| NoAnswer::NoLogin)?,
            _ => None,
        };
        let headers: Vec<(&str, &[u8])> = line
            .iter()
            .map(|line| ("Authorization", line.as_bytes()))
            .collect();
        let mut reply = exchange(&mut ours, to, ask, &body, &headers).await?;
        if *ask.sign() == Sign::Http {
            reply.secrets.add(&self.password);
            if reply.status == 401 && sign_in.refused(&reply.challenges).is_ok() {
                // Asked how it wants to be asked, and now as it wants it.
                drop(sign_in);
                return self.call(to, ask).await;
            }
            if reply.status != 401 {
                sign_in.accepted();
            }
        }
        Ok(reply)
    }

    async fn token(&self, created: DateTime<Utc>) -> Option<Token> {
        Some(Token::new(USER, &self.password, created))
    }
}

/// The same device on a socket of this computer, behind TLS with a certificate
/// it made itself.
async fn on_a_socket(seen: Arc<Mutex<Vec<String>>>) -> (u16, TlsConnector) {
    let own = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_owned()]).unwrap();
    let certificate = own.cert.der().clone();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(own.signing_key.serialize_der());
    let ring = Arc::new(rustls::crypto::ring::default_provider());
    let theirs = rustls::ServerConfig::builder_with_provider(ring.clone())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certificate.clone()], key.into())
        .unwrap();
    let mut known = rustls::RootCertStore::empty();
    known.add(certificate).unwrap();
    let ours = rustls::ClientConfig::builder_with_provider(ring)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(known)
        .with_no_client_auth();

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let tls = TlsAcceptor::from(Arc::new(theirs));
    // It ends with the test, whose runtime it runs on.
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            if let Ok(io) = tls.accept(socket).await {
                device(io, seen.clone()).await;
            }
        }
    });
    (port, TlsConnector::from(Arc::new(ours)))
}

/// From a question to a fact, through every layer there is, login included.
#[tokio::test]
async fn a_device_is_read_and_changed_through_a_pair_of_pipes() {
    the_whole_way(false).await;
}

#[tokio::test]
async fn a_device_is_read_and_changed_through_a_socket_and_tls() {
    the_whole_way(true).await;
}

async fn the_whole_way(by_socket: bool) {
    for (password, fine) in [(PASSWORD, true), ("wrong", false)] {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let socket = match by_socket {
            true => Some(on_a_socket(seen.clone()).await),
            false => None,
        };
        let caller = Arc::new(Caller {
            sign_in: tokio::sync::Mutex::new(SignIn::new(
                Some(Login::new(USER, password)),
                Basic::Never,
            )),
            password: password.to_owned(),
            device: seen.clone(),
            socket,
        });
        let device = Device::meet(caller).await;
        let told = device
            .ask(Op::GetDeviceInformation, Args::none(), Purpose::Read)
            .await;
        if !fine {
            let why = told.unwrap_err();
            assert!(matches!(why, Failure::Login { .. }), "{why}");
            assert_eq!(why.word(), Word::Refused);
            // Once with the wrong one and never again: after a few of those a
            // camera shuts everybody out.
            let args = Args::none();
            device
                .ask(Op::GetHostname, args, Purpose::Read)
                .await
                .unwrap_err();
            let seen = seen.lock().unwrap();
            assert_eq!(
                seen.iter()
                    .filter(|s| s.contains("signed"))
                    .collect::<Vec<_>>(),
                ["401 signed"]
            );
            continue;
        }
        let told = told.unwrap();
        assert_eq!(told.said("Manufacturer").map(str::is_empty), Some(false));
        let request = hostname().0;
        device.send(&request).await.unwrap();
        assert_eq!(seen.lock().unwrap().last().unwrap(), "200 signed");
    }
}
