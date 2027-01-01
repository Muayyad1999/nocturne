use futures::StreamExt;
use nocturne_identify::Packs;
use pretty_assertions::assert_eq;
use std::net::UdpSocket as Plain;

use super::*;

/// The maker's group, which nobody else on this computer listens to.
const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 251);

/// A card of the loopback network. It has two addresses in every test of two cards: 127.0.0.1 and
/// 127.0.0.2 are both this computer, wherever this runs.
fn card(last: u8) -> Card {
    Card {
        name: if last == 1 { "lo" } else { "lo2" }.to_owned(),
        address: Ipv4Addr::new(127, 0, 0, last).into(),
        prefix: 8,
        tunnel: false,
    }
}

fn packet(port: u16, to: &[To], hear: Option<Hear>) -> Packet {
    Packet {
        to: to.to_vec(),
        port,
        group: Some(GROUP.into()),
        bytes: b"who is there?".to_vec(),
        again_ms: Vec::new(),
        hear_ms: 400,
        hear,
    }
}

fn each(addresses: &[&str]) -> Targets {
    Targets::Each {
        addresses: addresses
            .iter()
            .map(|address| address.parse().unwrap())
            .collect(),
        a_second: 500,
    }
}

/// A device on its own thread: for every question it gives back what `answer` makes of it.
struct Device {
    port: u16,
    asked: Arc<Mutex<Vec<(SocketAddr, Vec<u8>)>>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Device {
    fn at(
        address: &str,
        port: u16,
        answer: impl Fn(SocketAddr, &[u8]) -> Vec<Vec<u8>> + Send + 'static,
    ) -> Device {
        let socket = Plain::bind((address, port)).unwrap();
        Device::with(socket, answer)
    }

    fn with(
        socket: Plain,
        answer: impl Fn(SocketAddr, &[u8]) -> Vec<Vec<u8>> + Send + 'static,
    ) -> Device {
        use std::sync::atomic::{AtomicBool, Ordering};

        socket
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let port = socket.local_addr().unwrap().port();
        let asked = Arc::<Mutex<Vec<(SocketAddr, Vec<u8>)>>>::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (heard, stopped) = (asked.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut buffer = [0u8; 2048];
            while !stopped.load(Ordering::Relaxed) {
                let Ok((length, from)) = socket.recv_from(&mut buffer) else {
                    continue;
                };
                heard
                    .lock()
                    .unwrap()
                    .push((from, buffer[..length].to_vec()));
                for (nth, answer) in answer(from, &buffer[..length]).iter().enumerate() {
                    // A real segment is no faster, and no buffer of the system is the measure here.
                    if nth % 20 == 19 {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    let _ = socket.send_to(answer, from);
                }
            }
        });
        Device {
            port,
            asked,
            stop,
            thread: Some(thread),
        }
    }

    fn asked(&self) -> Vec<(SocketAddr, Vec<u8>)> {
        self.asked.lock().unwrap().clone()
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A UDP port nobody has just now.
fn free_port() -> u16 {
    Plain::bind("0.0.0.0:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn is_free(port: u16) -> bool {
    // Windows keeps a card's port and everybody's port apart, so both are tried.
    [Ipv4Addr::UNSPECIFIED, Ipv4Addr::LOCALHOST]
        .into_iter()
        .all(|at| Plain::bind((at, port)).is_ok())
}

/// A socket that hears the group on loopback, as a device there would.
fn in_the_group() -> Plain {
    let socket = Plain::bind("0.0.0.0:0").unwrap();
    socket
        .join_multicast_v4(&GROUP, &Ipv4Addr::LOCALHOST)
        .unwrap();
    socket
}

#[tokio::test]
async fn sixty_devices_at_one_address_give_sixty_answers() {
    // Sixty door stations fresh from their boxes, all at the address of the works. The form is the
    // published example of the pack (`asks.yaml`, dahua_search).
    let packs = Packs::built_in();
    let finder = packs.finder("dahua_search").unwrap();
    let answers: Vec<Vec<u8>> = (0..60)
        .map(|nth| {
            let text = format!(
                "{{\"mac\":\"3c:ef:8c:00:01:{nth:02x}\",\"method\":\"client.notifyDevInfo\",\
                 \"params\":{{\"deviceInfo\":{{\"DeviceType\":\"VTO2000A\",\
                 \"IPv4Address\":{{\"IPAddress\":\"192.168.1.110\"}}}}}}}}"
            );
            let mut answer = b"\x20\0\0\0DHIP".to_vec();
            answer.extend([0; 24]);
            answer.extend(text.bytes());
            answer
        })
        .collect();
    let device = Device::at("127.0.0.1", 0, move |_, _| answers.clone());
    let question = Packet {
        port: device.port,
        // Asked twice, and answered twice by every one of them.
        again_ms: vec![100],
        hear_ms: 700,
        ..finder.question("")
    };
    let mut search = ask(question, each(&["127.0.0.1"]));
    let mut macs = HashSet::new();
    let mut count = 0;
    while let Some(heard) = search.next().await {
        count += 1;
        assert_eq!(heard.from.ip().to_string(), "127.0.0.1");
        let seen = finder
            .read("", &heard.bytes, heard.at, &heard.from.to_string())
            .unwrap();
        macs.extend(
            seen.iter()
                .filter(|seen| seen.field == finder.one_is)
                .map(|seen| seen.value.to_string()),
        );
    }
    assert_eq!((count, macs.len()), (60, 60));
    let report = search.report();
    assert_eq!((report.sent, report.heard, report.again), (2, 60, 60));
    assert_eq!(report.troubles, []);
}

#[tokio::test]
async fn a_question_leaves_by_every_card_and_the_answer_names_it() {
    // It answers with the address it was asked from: that is the card the question left by.
    let device = Device::with(in_the_group(), |from, _| {
        vec![from.ip().to_string().into_bytes()]
    });
    let cards = vec![card(1), card(2)];
    let search = ask(
        packet(device.port, &[To::Group], None),
        Targets::Everybody { cards },
    );
    let heard: Vec<Heard> = search.collect().await;
    let mut pairs: Vec<(String, String)> = heard
        .iter()
        .map(|heard| {
            (
                String::from_utf8(heard.bytes.clone()).unwrap(),
                heard.card.name.clone(),
            )
        })
        .collect();
    pairs.sort();
    assert_eq!(
        pairs,
        [
            ("127.0.0.1".to_owned(), "lo".to_owned()),
            ("127.0.0.2".to_owned(), "lo2".to_owned()),
        ]
    );
    assert_eq!(device.asked().len(), 2, "through each card once");
}

#[tokio::test]
async fn a_port_somebody_else_holds_is_said_and_the_search_goes_on() {
    // The maker's own tool, which wants the port for itself.
    let tool = Plain::bind("0.0.0.0:0").unwrap();
    let held = tool.local_addr().unwrap().port();
    let device = Device::with(in_the_group(), |_, _| vec![b"here".to_vec()]);
    let hear = Hear {
        udp: held,
        join: Some(GROUP.into()),
        always: false,
    };
    let cards = vec![card(1)];
    let mut search = ask(
        packet(device.port, &[To::Group], Some(hear)),
        Targets::Everybody { cards },
    );
    // Windows lets two programs hear at one port, unless the first forbade it, which takes an
    // option no safe call sets: there this search hears beside the tool and misses nothing.
    let said: &[Trouble] = if cfg!(windows) {
        &[]
    } else {
        &[Trouble::PortHeld { port: held }]
    };
    assert_eq!(
        search.report().troubles,
        said,
        "said before the first answer"
    );
    let heard = search
        .next()
        .await
        .expect("the device answers us all the same");
    assert_eq!(heard.bytes, b"here");
    drop(tool);
}

#[tokio::test]
async fn no_port_is_open_when_no_search_runs() {
    let port = free_port();
    let hear = Hear {
        udp: port,
        join: Some(GROUP.into()),
        always: true,
    };
    let start = || {
        ask(
            packet(port, &[To::Group], Some(hear)),
            Targets::Everybody {
                cards: vec![card(1)],
            },
        )
    };
    assert!(is_free(port));
    let mut search = start();
    assert!(!is_free(port), "it hears");
    while search.next().await.is_some() {}
    assert!(
        is_free(port),
        "its end closes the port, though the stream is still held"
    );
    assert!(search.next().await.is_none(), "over is over");

    let search = start();
    assert!(!is_free(port));
    drop(search);
    assert!(is_free(port), "so does giving it up");
}

#[tokio::test]
async fn an_answer_to_the_group_is_heard_and_our_own_question_is_not_one() {
    let port = free_port();
    let hear = Hear {
        udp: port,
        join: Some(GROUP.into()),
        always: false,
    };
    // Some firmware answers to everybody and not to whoever asked.
    let answering = Plain::bind("127.0.0.1:0").unwrap();
    answering.set_multicast_loop_v4(true).unwrap();
    let cards = vec![card(1)];
    let mut search = ask(
        packet(port, &[To::Group], Some(hear)),
        Targets::Everybody { cards },
    );
    socket2::SockRef::from(&answering)
        .set_multicast_if_v4(&Ipv4Addr::LOCALHOST)
        .unwrap();
    answering.send_to(b"I am", (GROUP, port)).unwrap();
    let mut heard = Vec::new();
    while let Some(next) = search.next().await {
        heard.push(next.bytes);
    }
    assert_eq!(heard, [b"I am".to_vec()]);
    let report = search.report();
    assert_eq!(
        report.heard_itself,
        ["lo"],
        "nothing stands between us and the card"
    );
    assert!(hears_itself(&card(1)).await.unwrap());
}

#[tokio::test]
async fn what_devices_say_by_themselves_is_heard_without_asking_anything() {
    let port = free_port();
    let hear = Hear {
        udp: port,
        join: Some(GROUP.into()),
        always: true,
    };
    let mut search = listen(hear, vec![card(1)], 300);
    let speaking = Plain::bind("127.0.0.1:0").unwrap();
    speaking.send_to(b"hello", ("127.0.0.1", port)).unwrap();
    assert_eq!(search.next().await.unwrap().bytes, b"hello");
    assert!(search.next().await.is_none());
    assert_eq!(search.report().sent, 0);
}

#[tokio::test]
async fn only_whoever_was_asked_is_heard() {
    let stranger = Plain::bind("127.0.0.3:0").unwrap();
    let device = Device::at("127.0.0.1", 0, move |from, _| {
        // Somebody else answers in its place, faster.
        stranger.send_to(b"me, me", from).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        vec![b"here".to_vec()]
    });
    let question = packet(device.port, &[To::OneAddress], None);
    let mut search = ask(question, each(&["127.0.0.1", "8.8.8.8", "127.0.0.1"]));
    let mut heard = Vec::new();
    while let Some(next) = search.next().await {
        heard.push(next.bytes);
    }
    assert_eq!(heard, [b"here".to_vec()]);
    let report = search.report();
    assert_eq!((report.sent, report.dropped), (1, 1));
    assert!(
        matches!(&report.troubles[..], [Trouble::LeftOut { address, .. }]
            if address.to_string() == "8.8.8.8"),
        "a public address is left out, and said so: {report:?}"
    );
}

#[tokio::test]
async fn a_flood_from_one_address_is_cut_and_counted() {
    let device = Device::at("127.0.0.1", 0, |_, _| {
        (0..700).map(|nth| format!("{nth}").into_bytes()).collect()
    });
    let mut search = ask(
        packet(device.port, &[To::OneAddress], None),
        each(&["127.0.0.1"]),
    );
    while search.next().await.is_some() {}
    let report = search.report();
    assert_eq!(report.heard, u64::from(ANSWERS_OF_ONE));
    assert!(report.dropped > 0);
}

#[tokio::test(start_paused = true)]
async fn addresses_are_asked_one_after_the_other_and_not_faster_than_allowed() {
    // Nothing is listening: this is about what is sent and when. The clock is the test's own.
    let addresses = (0..100)
        .map(|nth| Ipv4Addr::new(127, 1, 0, nth).into())
        .collect();
    let question = Packet {
        again_ms: vec![50],
        ..packet(free_port(), &[To::OneAddress], None)
    };
    let began = Instant::now();
    let search = ask(
        question,
        Targets::Each {
            addresses,
            a_second: 100,
        },
    );
    let report = search.report.clone();
    let heard: Vec<Heard> = search.collect().await;
    assert!(heard.is_empty());
    assert_eq!(report.lock().unwrap().sent, 200);
    // Two hundred packets at a hundred in a second, and then the hearing.
    let took = began.elapsed();
    assert!(
        took >= Duration::from_millis(1_980 + 400) && took < Duration::from_millis(2_600),
        "{took:?}"
    );
}

#[tokio::test]
async fn a_search_that_only_goes_to_everybody_is_not_sent_to_single_addresses() {
    for (to, targets) in [
        (To::Group, each(&["127.0.0.1"])),
        (
            To::OneAddress,
            Targets::Everybody {
                cards: vec![card(1)],
            },
        ),
    ] {
        let mut search = ask(packet(free_port(), &[to], None), targets);
        assert!(search.next().await.is_none());
        let report = search.report();
        assert_eq!(
            (report.sent, &report.troubles[..]),
            (0, &[Trouble::NotThisWay][..])
        );
    }
    let mut nowhere = ask(
        packet(free_port(), &[To::Group], None),
        Targets::Everybody { cards: Vec::new() },
    );
    assert!(nowhere.next().await.is_none());
    assert_eq!(nowhere.report().troubles, [Trouble::NoCard]);
}

#[test]
fn a_broadcast_goes_to_everybody_whatever_network_they_are_in() {
    // A camera at the address of the works hears 255.255.255.255 and not the broadcast address of
    // our network. Looked at before it goes out: on loopback nothing is broadcast.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut report = Report::default();
        let running = open(
            packet(37810, &[To::Group, To::Broadcast, To::OneAddress], None),
            Targets::Everybody {
                cards: vec![card(1)],
            },
            &mut report,
        );
        let to: Vec<String> = running.sends.iter().map(|due| due.to.to_string()).collect();
        assert_eq!(to, ["239.255.255.251:37810", "255.255.255.255:37810"]);
    });
}

#[tokio::test]
async fn an_address_nothing_can_be_sent_to_is_named_and_not_passed_for_silent() {
    // Nothing goes to port 0 on any system: the same failure as a network no route leads to.
    let question = Packet {
        again_ms: vec![20],
        ..packet(0, &[To::OneAddress], None)
    };
    let mut search = ask(question, each(&["127.0.0.1", "127.0.0.2"]));
    assert!(search.next().await.is_none());
    let report = search.report();
    assert_eq!(report.sent, 0);
    let left: Vec<String> = report
        .troubles
        .iter()
        .map(|trouble| match trouble {
            Trouble::LeftOut { address, .. } => address.to_string(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(left, ["127.0.0.1", "127.0.0.2"], "each once, asked twice");
    let said = report.troubles[0].to_string();
    assert!(said.starts_with("127.0.0.1 was not asked: "), "{said}");
}

#[test]
fn a_held_port_says_what_to_do_about_it() {
    let said = Trouble::PortHeld { port: 37810 }.to_string();
    assert!(
        said.contains("UDP port 37810") && said.contains("close that program"),
        "{said}"
    );
}
