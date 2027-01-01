//! The client against the in-crate agent, over real UDP sockets on the loopback interface.
//! Nothing here needs an external daemon.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use nocturne_snmp::{
    Agent, Auth, AuthProtocol, Client, ClientConfig, Oid, SnmpError, Value, VarBind, names, oids,
};
use tokio::net::UdpSocket;
use tokio::sync::watch;
use tokio::task::JoinHandle;

type View = BTreeMap<Oid, Value>;

fn oid(text: &str) -> Oid {
    text.parse().expect("valid OID")
}

/// A simulated access switch: the system group and `ports` interfaces.
fn switch_view(ports: u32) -> View {
    let mut view = View::new();
    let mut put = |name: &str, value: Value| {
        view.insert(oid(name), value);
    };
    put(
        oids::SYS_DESCR,
        Value::from("Nocturne simulated switch, software 1.0"),
    );
    put(
        oids::SYS_OBJECT_ID,
        Value::Oid(oid("1.3.6.1.4.1.99999.1.1")),
    );
    put(oids::SYS_UP_TIME, Value::TimeTicks(123_456));
    put(oids::SYS_CONTACT, Value::from("noc@example.net"));
    put(oids::SYS_NAME, Value::from("lab-sw1"));
    put(oids::SYS_LOCATION, Value::from("rack 12"));
    put(oids::IF_NUMBER, Value::Integer(i64::from(ports)));
    for port in 1..=ports {
        let mut cell = |column: &str, value: Value| {
            view.insert(oid(column).child(port), value);
        };
        cell(oids::IF_INDEX, Value::Integer(i64::from(port)));
        cell(
            oids::IF_DESCR,
            Value::from(format!("GigabitEthernet0/{port}")),
        );
        cell(oids::IF_TYPE, Value::Integer(6));
        cell(
            oids::IF_PHYS_ADDRESS,
            Value::OctetString(vec![0x00, 0x1b, 0x21, 0x00, 0x00, port as u8]),
        );
        cell(
            oids::IF_OPER_STATUS,
            Value::Integer(if port.is_multiple_of(3) { 2 } else { 1 }),
        );
        // A 32-bit counter with the top bit set, and a 64-bit one beyond 32 bits.
        cell(oids::IF_IN_OCTETS, Value::Counter32(0xf000_0000 + port));
        cell(
            oids::IF_HC_IN_OCTETS,
            Value::Counter64((1 << 40) + u64::from(port)),
        );
        cell(oids::IF_HIGH_SPEED, Value::Gauge32(1000));
        // Only every other port has a description: a sparse column.
        if port.is_multiple_of(2) {
            cell(
                oids::IF_ALIAS,
                Value::from(format!("uplink to host-{port}")),
            );
        }
    }
    view
}

/// An agent serving `view`, and the task running it.
struct Running {
    agent: Agent,
    task: JoinHandle<Result<(), SnmpError>>,
}

impl Running {
    async fn start(view: View) -> Running {
        let agent = Agent::bind("127.0.0.1:0".parse().unwrap(), "public")
            .await
            .expect("bind agent");
        agent.set_view(view);
        let task = tokio::spawn(agent.clone().run());
        Running { agent, task }
    }

    fn addr(&self) -> SocketAddr {
        self.agent.local_addr()
    }

    async fn client(&self, auth: Auth) -> Client {
        client(self.addr(), auth, 1000, 0).await
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn client(target: SocketAddr, auth: Auth, timeout_ms: u64, retries: u32) -> Client {
    let mut config = ClientConfig::new(target, auth);
    config.timeout = Duration::from_millis(timeout_ms);
    config.retries = retries;
    Client::connect(config).await.expect("create client")
}

fn v1() -> Auth {
    Auth::V1 {
        community: "public".into(),
    }
}

fn v2c() -> Auth {
    Auth::V2c {
        community: "public".into(),
    }
}

/// What a walk of the whole view must return for a protocol version.
fn expected_walk(view: &View, with_counter64: bool) -> Vec<VarBind> {
    view.iter()
        .filter(|(_, value)| with_counter64 || !matches!(value, Value::Counter64(_)))
        .map(|(oid, value)| VarBind::new(oid.clone(), value.clone()))
        .collect()
}

// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn get_returns_values_exceptions_and_v1_errors() {
    let view = switch_view(4);
    let running = Running::start(view.clone()).await;
    let wanted = [
        oid(oids::SYS_NAME),
        oid(oids::SYS_UP_TIME),
        oid(oids::IF_IN_OCTETS).child(2),
        oid(oids::IF_PHYS_ADDRESS).child(3),
        oid(oids::SYS_OBJECT_ID),
    ];

    for auth in [v1(), v2c()] {
        let mut client = running.client(auth).await;
        let got = client.get(&wanted).await.unwrap();
        assert_eq!(got.len(), wanted.len());
        for (bind, requested) in got.iter().zip(&wanted) {
            assert_eq!(&bind.oid, requested);
            assert_eq!(&bind.value, &view[requested]);
        }
        assert_eq!(got[0].value.as_text().as_deref(), Some("lab-sw1"));
        assert_eq!(got[1].value.display(), "20m 34s");
        assert_eq!(got[2].value.as_u64(), Some(0xf000_0002));
        assert_eq!(got[3].value.display(), "00:1b:21:00:00:03");
        assert_eq!(
            names::describe(&got[2].oid).as_deref(),
            Some("ifInOctets.2")
        );
    }

    // SNMPv2c: what is missing comes back as an exception, in place.
    let mut client = running.client(v2c()).await;
    let got = client
        .get(&[
            oid(oids::SYS_NAME),
            oid(oids::IF_DESCR).child(99),
            oid("1.3.6.1.2.1.1.99.0"),
            oid(oids::IF_HC_IN_OCTETS).child(1),
        ])
        .await
        .unwrap();
    assert_eq!(got[0].value, Value::from("lab-sw1"));
    assert_eq!(got[1].value, Value::NoSuchInstance);
    assert_eq!(got[2].value, Value::NoSuchObject);
    assert_eq!(got[3].value, Value::Counter64((1 << 40) + 1));
    assert!(got[1].value.is_exception() && !got[3].value.is_exception());

    // SNMPv1: the request fails, and the index says which binding was at fault.
    let mut client = running.client(v1()).await;
    let error = client
        .get(&[
            oid(oids::SYS_NAME),
            oid(oids::SYS_CONTACT),
            oid("1.3.6.1.2.1.1.99.0"),
        ])
        .await
        .unwrap_err();
    assert!(
        matches!(
            error,
            SnmpError::Agent {
                status: 2,
                name: "noSuchName",
                index: 3
            }
        ),
        "{error:?}"
    );
    // Counter64 does not exist in SNMPv1.
    let error = client
        .get(&[oid(oids::IF_HC_IN_OCTETS).child(1)])
        .await
        .unwrap_err();
    assert!(
        matches!(
            error,
            SnmpError::Agent {
                status: 2,
                index: 1,
                ..
            }
        ),
        "{error:?}"
    );
}

#[tokio::test]
async fn get_next_steps_through_the_view() {
    let view = switch_view(2);
    let running = Running::start(view.clone()).await;
    let all: Vec<&Oid> = view.keys().collect();

    let mut client = running.client(v2c()).await;
    // From the root to the first object; from each object to the one after it.
    let first = client.get_next(&[oid("1.3")]).await.unwrap();
    assert_eq!(&first[0].oid, all[0]);
    for pair in all.windows(2) {
        let next = client
            .get_next(std::slice::from_ref(pair[0]))
            .await
            .unwrap();
        assert_eq!(&next[0].oid, pair[1]);
        assert_eq!(next[0].value, view[pair[1]]);
    }
    // Several at once, and past the end.
    let last = (*all.last().unwrap()).clone();
    let got = client
        .get_next(&[oid(oids::SYS_DESCR), oid("1.3.6.1.2.1.2"), last.clone()])
        .await
        .unwrap();
    assert_eq!(got[0].oid, oid(oids::SYS_OBJECT_ID));
    assert_eq!(got[1].oid, oid(oids::IF_NUMBER));
    assert_eq!(got[2], VarBind::new(last.clone(), Value::EndOfMibView));

    // SNMPv1 reports the end of the MIB as noSuchName.
    let mut client = running.client(v1()).await;
    let error = client
        .get_next(&[oid(oids::SYS_DESCR), last])
        .await
        .unwrap_err();
    assert!(
        matches!(
            error,
            SnmpError::Agent {
                status: 2,
                index: 2,
                ..
            }
        ),
        "{error:?}"
    );
}

#[tokio::test]
async fn bulk_walk_across_several_hundred_oids() {
    let view = switch_view(48);
    assert!(view.len() > 400, "{} objects", view.len());
    let running = Running::start(view.clone()).await;
    let everything = oid("1.3.6.1");

    // SNMPv2c with GETBULK, at several bulk sizes.
    //
    // A bulk response carrying several hundred objects is one large
    // datagram. Linux's loopback takes 64 KiB; macOS refuses anything over
    // `net.inet.udp.maxdgram` — 9216 by default — with EMSGSIZE at the
    // sender, so an agent there cannot answer the biggest asks at all and
    // the walk times out waiting. That is the host's limit rather than this
    // client's, and the smaller sizes still walk every object and exercise
    // every path through the loop.
    let big_datagrams = host_sends_datagram(16 * 1024).await;
    let sizes: &[u32] = if big_datagrams {
        &[1, 2, 7, 25, 100, 1000]
    } else {
        eprintln!(
            "skipping the larger max-repetitions: this host will not send a datagram big \
             enough to answer them"
        );
        &[1, 2, 7, 25]
    };
    let expected = expected_walk(&view, true);
    for max_repetitions in sizes.iter().copied() {
        let mut config = ClientConfig::new(running.addr(), v2c());
        config.max_repetitions = max_repetitions;
        let mut client = Client::connect(config).await.unwrap();
        let walked = client.walk(&everything, usize::MAX).await.unwrap();
        assert_eq!(
            walked.len(),
            expected.len(),
            "max-repetitions {max_repetitions}"
        );
        assert_eq!(walked, expected, "max-repetitions {max_repetitions}");
    }

    // SNMPv1 with GETNEXT: the same, minus the Counter64 objects.
    let mut client = running.client(v1()).await;
    let walked = client.walk(&everything, usize::MAX).await.unwrap();
    assert_eq!(walked, expected_walk(&view, false));
    assert!(walked.len() < expected.len());

    // Subtrees and limits.
    let mut client = running.client(v2c()).await;
    let descriptions = client.walk(&oid(oids::IF_DESCR), usize::MAX).await.unwrap();
    assert_eq!(descriptions.len(), 48);
    assert_eq!(
        descriptions[9].value.as_text().as_deref(),
        Some("GigabitEthernet0/10")
    );
    assert_eq!(descriptions[9].oid, oid(oids::IF_DESCR).child(10));
    let if_table = client.walk(&oid(oids::IF_TABLE), usize::MAX).await.unwrap();
    assert_eq!(if_table.len(), 48 * 6);
    for limit in [1, 24, 25, 26, 47, 48, 49, 5000] {
        let limited = client.walk(&oid(oids::IF_DESCR), limit).await.unwrap();
        assert_eq!(limited, descriptions[..limit.min(48)], "limit {limit}");
    }
    assert!(client.walk(&everything, 0).await.unwrap().is_empty());

    // Walking an instance yields the instance; walking a hole yields nothing.
    let single = client.walk(&oid(oids::SYS_NAME), usize::MAX).await.unwrap();
    assert_eq!(
        single,
        vec![VarBind::new(oid(oids::SYS_NAME), Value::from("lab-sw1"))]
    );
    assert!(
        client
            .walk(&oid("1.3.6.1.2.1.77"), usize::MAX)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        client
            .walk(&oid("1.3.6.1.2.1.1.5.0.1"), usize::MAX)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn table_pivots_columns_into_rows() {
    let view = switch_view(48);
    let running = Running::start(view).await;
    let columns = [
        oid(oids::IF_DESCR),
        oid(oids::IF_OPER_STATUS),
        oid(oids::IF_HC_IN_OCTETS),
        oid(oids::IF_ALIAS),
        // A column the agent does not have at all.
        oid(oids::IF_OUT_OCTETS),
    ];

    let mut client = running.client(v2c()).await;
    let table = client.table(&columns, usize::MAX).await.unwrap();
    assert_eq!(table.len(), 48);
    for (position, (index, row)) in table.iter().enumerate() {
        let port = position as u32 + 1;
        // Rows come in index order.
        assert_eq!(index, &vec![port]);
        assert_eq!(
            row[&columns[0]].as_text().as_deref(),
            Some(format!("GigabitEthernet0/{port}").as_str())
        );
        assert_eq!(
            row[&columns[1]].as_i64(),
            Some(if port.is_multiple_of(3) { 2 } else { 1 })
        );
        assert_eq!(row[&columns[2]].as_u64(), Some((1 << 40) + u64::from(port)));
        // The sparse column is present on even ports only; cells keep the column order.
        let present: Vec<&Oid> = row.keys().collect();
        if port.is_multiple_of(2) {
            assert_eq!(
                present,
                [&columns[0], &columns[1], &columns[2], &columns[3]]
            );
            assert_eq!(
                row[&columns[3]].as_text().as_deref(),
                Some(format!("uplink to host-{port}").as_str())
            );
        } else {
            assert_eq!(present, [&columns[0], &columns[1], &columns[2]]);
        }
    }

    // A row limit returns the first rows, complete.
    let limited = client.table(&columns, 5).await.unwrap();
    assert_eq!(limited.len(), 5);
    assert_eq!(
        limited.keys().collect::<Vec<_>>(),
        table.keys().take(5).collect::<Vec<_>>()
    );
    assert_eq!(limited[&vec![4u32]], table[&vec![4u32]]);
    assert!(client.table(&columns, 0).await.unwrap().is_empty());

    // SNMPv1 pivots too, without the Counter64 column.
    let mut client = running.client(v1()).await;
    let v1_table = client.table(&columns, usize::MAX).await.unwrap();
    assert_eq!(v1_table.len(), 48);
    assert!(v1_table.values().all(|row| !row.contains_key(&columns[2])));
    assert_eq!(v1_table[&vec![2u32]].len(), 3);
    assert_eq!(
        v1_table[&vec![2u32]][&columns[0]],
        table[&vec![2u32]][&columns[0]]
    );

    // A table that does not exist is empty, not an error.
    assert!(
        client
            .table(&[oid("1.3.6.1.2.1.99.1.1.1.4")], usize::MAX)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn too_big_responses_are_handled() {
    let view = switch_view(48);
    let running = Running::start(view.clone()).await;
    // The smallest message size every SNMP entity must accept (RFC 3417).
    running.agent.set_max_message_size(484);
    let mut client = running.client(v2c()).await;

    // 48 descriptions do not fit in 484 octets: the agent says tooBig, the client splits the
    // request until the pieces fit and still returns one answer, in order.
    let wanted: Vec<Oid> = (1..=48)
        .map(|port| oid(oids::IF_DESCR).child(port))
        .collect();
    let got = client.get(&wanted).await.unwrap();
    assert_eq!(got.len(), 48);
    for (bind, requested) in got.iter().zip(&wanted) {
        assert_eq!(&bind.oid, requested);
        assert_eq!(bind.value, view[requested]);
    }
    let next = client.get_next(&wanted).await.unwrap();
    assert_eq!(next.len(), 48);
    assert_eq!(next[0].oid, wanted[1]);

    // GETBULK responses are cut short by the agent; walks and tables continue regardless.
    let walked = client.walk(&oid("1.3.6.1"), usize::MAX).await.unwrap();
    assert_eq!(walked, expected_walk(&view, true));
    let columns = [
        oid(oids::IF_DESCR),
        oid(oids::IF_ALIAS),
        oid(oids::IF_HC_IN_OCTETS),
    ];
    let table = client.table(&columns, usize::MAX).await.unwrap();
    assert_eq!(table.len(), 48);
    assert_eq!(table.values().filter(|row| row.len() == 3).count(), 24);
    let bulk = client
        .get_bulk(&[oid(oids::IF_DESCR)], 0, 40)
        .await
        .unwrap();
    assert!(
        !bulk.is_empty() && bulk.len() < 40,
        "{} bindings",
        bulk.len()
    );

    // SNMPv1 at the same size limit.
    let mut v1_client = running.client(v1()).await;
    assert_eq!(v1_client.get(&wanted).await.unwrap(), got);
    assert_eq!(
        v1_client.walk(&oid("1.3.6.1"), usize::MAX).await.unwrap(),
        expected_walk(&view, false)
    );

    // One value that can never fit is a tooBig the client cannot cure.
    let mut big = view.clone();
    big.insert(
        oid("1.3.6.1.4.1.99999.9.1.0"),
        Value::OctetString(vec![0x55; 600]),
    );
    running.agent.set_view(big);
    let error = client
        .get(&[oid("1.3.6.1.4.1.99999.9.1.0")])
        .await
        .unwrap_err();
    assert!(
        matches!(
            error,
            SnmpError::Agent {
                status: 1,
                name: "tooBig",
                index: 0
            }
        ),
        "{error:?}"
    );
    // ...and with a larger limit it is served.
    running.agent.set_max_message_size(65_507);
    let got = client.get(&[oid("1.3.6.1.4.1.99999.9.1.0")]).await.unwrap();
    assert_eq!(got[0].value, Value::OctetString(vec![0x55; 600]));
}

#[tokio::test]
async fn timeouts_and_wrong_credentials() {
    let running = Running::start(switch_view(2)).await;
    let sys_name = [oid(oids::SYS_NAME)];

    // The wrong community gets no answer: a timeout after every attempt has run its course.
    let wrong = Auth::V2c {
        community: "private".into(),
    };
    let mut stranger = client(running.addr(), wrong, 100, 2).await;
    let started = Instant::now();
    let error = stranger.get(&sys_name).await.unwrap_err();
    let elapsed = started.elapsed();
    assert!(matches!(error, SnmpError::Timeout), "{error:?}");
    // How much longer it took says how busy the machine is, and nothing about the client: that
    // it goes on as soon as a timeout is over is for the tests behind the relay, below.
    assert!(elapsed >= Duration::from_millis(300), "{elapsed:?}");
    assert!(matches!(
        stranger.walk(&oid("1.3"), 10).await,
        Err(SnmpError::Timeout)
    ));
    assert!(matches!(
        stranger.table(&sys_name, 10).await,
        Err(SnmpError::Timeout)
    ));

    // This agent speaks v1 and v2c only: SNMPv3 discovery goes unanswered.
    let v3 = Auth::V3 {
        user: "operator".into(),
        auth: Some((AuthProtocol::Sha256, "a-passphrase".into())),
        privacy: None,
        context_name: String::new(),
    };
    let mut v3_client = client(running.addr(), v3, 100, 0).await;
    assert!(matches!(
        v3_client.get(&sys_name).await,
        Err(SnmpError::Timeout)
    ));

    // Nobody listening at all.
    let unused = UdpSocket::bind("127.0.0.1:0")
        .await
        .unwrap()
        .local_addr()
        .unwrap();
    let mut nobody = client(unused, v2c(), 100, 1).await;
    let started = Instant::now();
    assert!(matches!(
        nobody.get(&sys_name).await,
        Err(SnmpError::Timeout)
    ));
    assert!(started.elapsed() >= Duration::from_millis(200));

    // The right community still works, and so does the agent after all of the above.
    let mut friend = running.client(v2c()).await;
    assert_eq!(
        friend.get(&sys_name).await.unwrap()[0].value,
        Value::from("lab-sw1")
    );

    // SET is refused: this agent is read-only.
    let bind = VarBind::new(oid(oids::SYS_NAME), Value::from("renamed"));
    let error = friend.set(std::slice::from_ref(&bind)).await.unwrap_err();
    assert!(
        matches!(
            error,
            SnmpError::Agent {
                status: 17,
                name: "notWritable",
                index: 1
            }
        ),
        "{error:?}"
    );
    let error = running.client(v1()).await.set(&[bind]).await.unwrap_err();
    assert!(
        matches!(
            error,
            SnmpError::Agent {
                status: 2,
                name: "noSuchName",
                index: 1
            }
        ),
        "{error:?}"
    );
    assert_eq!(
        friend.get(&sys_name).await.unwrap()[0].value,
        Value::from("lab-sw1")
    );
}

/// The timeout of the clients behind a [`Relay`].
const TIMEOUT: Duration = Duration::from_millis(200);

/// The clock of a test, stopped: it moves when the test moves it and at no other time.
///
/// What happens to a reply that is late is a question of before and after, and a client that
/// waits by a running clock lets the machine answer it: one that stalls for longer than a
/// timeout turns a reply that is on its way into one that never came, or into an extra
/// transmission nobody counted on.
///
/// Paused, tokio's clock still runs on to the next timer whenever there is nothing to do, and
/// a datagram between two sockets is nothing to do. It stands while a blocking task runs, so
/// one runs for as long as this lives.
struct StoppedClock {
    _runs: mpsc::Sender<()>,
}

impl StoppedClock {
    fn stop() -> StoppedClock {
        let (runs, over) = mpsc::channel::<()>();
        drop(tokio::task::spawn_blocking(move || {
            // About a minute, and no longer: a client that takes no notice of its answer would
            // wait for ever. Let go, the clock runs on to that client's timeout, and its test
            // fails instead of hanging. Counted in waits, so that a machine that stood still
            // for a minute has used up one of them and not the minute.
            for _ in 0..6_000 {
                if over.recv_timeout(Duration::from_millis(10)) != Err(RecvTimeoutError::Timeout) {
                    return;
                }
            }
        }));
        tokio::time::pause();
        StoppedClock { _runs: runs }
    }
}

/// Time for datagrams to arrive in, which the stopped clock knows nothing of.
async fn a_moment() {
    tokio::task::spawn_blocking(|| std::thread::sleep(Duration::from_millis(3)))
        .await
        .unwrap();
}

/// A UDP relay between a client and the agent that loses requests and holds back replies.
struct Relay {
    addr: SocketAddr,
    /// How many requests have arrived from the client.
    arrived: watch::Receiver<usize>,
    /// Replies sent back to the client.
    answered: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}

impl Relay {
    /// Requests are numbered from 0 as they arrive. Those in `lost` vanish. For each
    /// `(request, until)` in `held`, the reply to `request` is held back until request `until`
    /// has arrived.
    async fn start(agent: SocketAddr, lost: &[usize], held: &[(usize, usize)]) -> Relay {
        let (lost, held) = (lost.to_vec(), held.to_vec());
        let front = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let addr = front.local_addr().unwrap();
        let answered = Arc::new(AtomicUsize::new(0));
        let replies = Arc::clone(&answered);
        let (count, arrived) = watch::channel(0usize);
        let task = tokio::spawn(async move {
            let mut buf = vec![0u8; 65_535];
            for number in 0.. {
                let Ok((len, client)) = front.recv_from(&mut buf).await else {
                    return;
                };
                // Counted before anything it releases is sent: whoever gets that reply finds
                // this request counted.
                count.send_replace(number + 1);
                if lost.contains(&number) {
                    continue;
                }
                let request = buf[..len].to_vec();
                let (front, replies) = (Arc::clone(&front), Arc::clone(&replies));
                let until = held
                    .iter()
                    .find(|(request, _)| *request == number)
                    .map(|(_, until)| *until);
                let mut arrived = count.subscribe();
                // Each request gets its own socket towards the agent, so its reply finds the
                // way back without any bookkeeping.
                tokio::spawn(async move {
                    let back = UdpSocket::bind("127.0.0.1:0").await.unwrap();
                    back.send_to(&request, agent).await.unwrap();
                    let mut reply = vec![0u8; 65_535];
                    let (len, _) = back.recv_from(&mut reply).await.unwrap();
                    if let Some(until) = until {
                        // Numbered from 0: request `until` is in once more than `until` are.
                        let released = arrived.wait_for(|count| *count > until).await.is_ok();
                        if !released {
                            return;
                        }
                    }
                    if front.send_to(&reply[..len], client).await.is_ok() {
                        replies.fetch_add(1, Ordering::SeqCst);
                    }
                });
            }
        });
        Relay {
            addr,
            arrived,
            answered,
            task,
        }
    }

    /// A client that gives each transmission one [`TIMEOUT`].
    async fn client(&self, retries: u32) -> Client {
        client(self.addr, v2c(), TIMEOUT.as_millis() as u64, retries).await
    }

    /// Lets a timeout pass after each of these requests, once it has arrived: the client waits
    /// for an answer to it in vain. Until the timeout is over it waits, and sends nothing.
    async fn time_out_after(&self, requests: &[usize]) {
        for &request in requests {
            let mut moments = 0;
            while self.seen() <= request {
                moments += 1;
                assert!(moments < 10_000, "request {request} never came");
                a_moment().await;
            }
            tokio::time::advance(TIMEOUT - Duration::from_millis(1)).await;
            a_moment().await;
            assert_eq!(self.seen(), request + 1, "sent again before the timeout");
            // Two: tokio's timers go off at whole milliseconds, the next one after their time.
            tokio::time::advance(Duration::from_millis(2)).await;
        }
    }

    fn seen(&self) -> usize {
        *self.arrived.borrow()
    }

    fn answered(&self) -> usize {
        self.answered.load(Ordering::SeqCst)
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[tokio::test]
async fn retries_recover_lost_datagrams() {
    let running = Running::start(switch_view(8)).await;
    let _clock = StoppedClock::stop();
    let sys_name = [oid(oids::SYS_NAME)];
    let lab_sw1 = Value::from("lab-sw1");

    // Two transmissions lost, two retries configured: the third one gets through.
    let relay = Relay::start(running.addr(), &[0, 1], &[]).await;
    let mut patient = relay.client(2).await;
    let (got, ()) = tokio::join!(patient.get(&sys_name), relay.time_out_after(&[0, 1]));
    assert_eq!(got.unwrap()[0].value, lab_sw1);
    assert_eq!(relay.seen(), 3);
    // The link is clean now: a whole walk goes through without further retransmissions.
    let walked = patient
        .walk(&oid(oids::IF_DESCR), usize::MAX)
        .await
        .unwrap();
    assert_eq!(walked.len(), 8);
    assert_eq!(relay.seen(), 4);

    // The same loss with one retry fewer is a timeout.
    let relay = Relay::start(running.addr(), &[0, 1], &[]).await;
    let mut impatient = relay.client(1).await;
    let (got, ()) = tokio::join!(impatient.get(&sys_name), relay.time_out_after(&[0, 1]));
    assert!(matches!(got, Err(SnmpError::Timeout)), "{got:?}");
    assert_eq!(relay.seen(), 2);
    // The next request has a retry to spare again.
    assert_eq!(impatient.get(&sys_name).await.unwrap()[0].value, lab_sw1);
    assert_eq!(relay.seen(), 3);

    // Losses in the middle of a walk are ridden out as well: three requests of three rows
    // each, the second sent twice and the third three times.
    let relay = Relay::start(running.addr(), &[1, 3, 4], &[]).await;
    let mut config = ClientConfig::new(relay.addr, v2c());
    config.timeout = TIMEOUT;
    config.retries = 2;
    config.max_repetitions = 3;
    let mut walker = Client::connect(config).await.unwrap();
    let column = oid(oids::IF_DESCR);
    let (walked, ()) = tokio::join!(
        walker.walk(&column, usize::MAX),
        relay.time_out_after(&[1, 3, 4])
    );
    let walked = walked.unwrap();
    assert_eq!(walked.len(), 8);
    assert!(walked.windows(2).all(|pair| pair[0].oid < pair[1].oid));
    assert_eq!(relay.seen(), 6);
}

/// What is no answer is ignored, and is no reason to wait longer for the one that is: a device
/// that keeps sending what nobody asked for would hold its poll, and whoever waits for that,
/// for as long as it likes.
#[tokio::test]
async fn strays_do_not_make_the_client_wait_any_longer() {
    let _clock = StoppedClock::stop();
    let device = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = device.local_addr().unwrap();
    let mut client = client(addr, v2c(), TIMEOUT.as_millis() as u64, 1).await;
    let chatter = async {
        let mut request = [0u8; 1_500];
        // The request, and the one retry.
        for _ in 0..2 {
            // By the clock that stands still: it runs out only when that lets go, for a client
            // that never asks again.
            let (_, from) = tokio::time::timeout(TIMEOUT * 10, device.recv_from(&mut request))
                .await
                .expect("the client asks, and asks again")
                .unwrap();
            for _ in 0..3 {
                tokio::time::advance(TIMEOUT / 4).await;
                device.send_to(b"nobody asked", from).await.unwrap();
                a_moment().await;
            }
            // Past the timeout, not up to it: tokio lets a timer go off at the next whole
            // millisecond.
            tokio::time::advance(TIMEOUT / 4 + Duration::from_millis(2)).await;
        }
    };
    let started = tokio::time::Instant::now();
    let sys_name = [oid(oids::SYS_NAME)];
    let (got, ()) = tokio::join!(client.get(&sys_name), chatter);
    assert!(matches!(got, Err(SnmpError::Timeout)), "{got:?}");
    // By the clock that only this test moves, so whatever the machine is busy with.
    assert_eq!(started.elapsed(), (TIMEOUT + Duration::from_millis(2)) * 2);
}

#[tokio::test]
async fn late_replies_are_matched_or_ignored() {
    let running = Running::start(switch_view(8)).await;
    let _clock = StoppedClock::stop();
    let sys_name = [oid(oids::SYS_NAME)];

    // The reply to the first transmission is held back until the retry has arrived, and the
    // retry is lost: the late reply arrives while the client waits for the retry's answer. It
    // carries the request id of this very request, and is taken.
    let relay = Relay::start(running.addr(), &[1], &[(0, 1)]).await;
    let mut client_a = relay.client(1).await;
    let (got, ()) = tokio::join!(client_a.get(&sys_name), relay.time_out_after(&[0]));
    assert_eq!(got.unwrap()[0].value, Value::from("lab-sw1"));
    assert_eq!(relay.seen(), 2);

    // Here the retry is answered at once, and the held-back first reply turns up when the
    // third of the requests that follow arrives, ahead of that request's own answer. It must
    // not be taken for the answer to that one or to any other.
    let relay = Relay::start(running.addr(), &[], &[(0, 4)]).await;
    let mut client_b = relay.client(1).await;
    let (got, ()) = tokio::join!(client_b.get(&sys_name), relay.time_out_after(&[0]));
    assert_eq!(got.unwrap()[0].value, Value::from("lab-sw1"));
    for port in 1..=8 {
        let wanted = oid(oids::IF_DESCR).child(port);
        let got = client_b.get(std::slice::from_ref(&wanted)).await.unwrap();
        assert_eq!(got[0].oid, wanted);
        assert_eq!(
            got[0].value.as_text().as_deref(),
            Some(format!("GigabitEthernet0/{port}").as_str())
        );
    }
    assert_eq!(
        (relay.seen(), relay.answered()),
        (10, 10),
        "every request was answered, the held-back one in the middle of the others"
    );
}

#[tokio::test]
async fn view_updates_are_atomic() {
    // Two objects that always change together.
    const FIRST: &str = "1.3.6.1.4.1.99999.2.1.0";
    const SECOND: &str = "1.3.6.1.4.1.99999.2.2.0";
    const GENERATIONS: u32 = 300;
    fn view_for(generation: u32) -> View {
        let mut view = switch_view(4);
        view.insert(oid(FIRST), Value::Counter32(generation));
        view.insert(oid(SECOND), Value::Counter32(generation));
        view
    }
    let pair = [oid(FIRST), oid(SECOND)];
    let running = Running::start(view_for(0)).await;

    let agent = running.agent.clone();
    let updater = tokio::spawn(async move {
        for generation in 1..=GENERATIONS {
            agent.set_view(view_for(generation));
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    });

    let mut client = running.client(v2c()).await;
    let mut generations = Vec::new();
    while !updater.is_finished() {
        let got = client.get(&pair).await.unwrap();
        // Never half of one view and half of the next.
        assert_eq!(got[0].value, got[1].value);
        generations.push(got[0].value.as_u64().unwrap());
        // The same holds across the bindings of a bulk response.
        let bulk = client
            .get_bulk(&[oid("1.3.6.1.4.1.99999.2")], 0, 2)
            .await
            .unwrap();
        assert_eq!(bulk[0].value, bulk[1].value);
    }
    updater.await.unwrap();
    assert!(
        generations.windows(2).all(|pair| pair[0] <= pair[1]),
        "updates are seen in order"
    );
    assert!(
        generations.len() > 20,
        "only {} polls during the updates",
        generations.len()
    );
    assert_eq!(
        client.get(&pair).await.unwrap()[0].value,
        Value::Counter32(GENERATIONS)
    );

    // An empty view is a valid view.
    running.agent.set_view(View::new());
    let got = client.get(&[oid(oids::SYS_NAME)]).await.unwrap();
    assert_eq!(got[0].value, Value::NoSuchObject);
    assert!(
        client
            .walk(&oid("1.3"), usize::MAX)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn many_clients_share_one_agent() {
    let view = switch_view(24);
    let running = Running::start(view.clone()).await;
    let expected = expected_walk(&view, true);

    let mut tasks = Vec::new();
    for worker in 0..32u32 {
        let addr = running.addr();
        let expected = expected.clone();
        tasks.push(tokio::spawn(async move {
            let mut client = client(addr, v2c(), 2000, 1).await;
            for _ in 0..3 {
                let walked = client.walk(&oid("1.3.6.1"), usize::MAX).await.unwrap();
                assert_eq!(walked, expected, "worker {worker}");
            }
            let port = worker % 24 + 1;
            let got = client
                .get(&[oid(oids::IF_INDEX).child(port)])
                .await
                .unwrap();
            assert_eq!(got[0].value, Value::Integer(i64::from(port)));
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
}

#[tokio::test]
async fn the_agent_serves_only_while_run_is_polled() {
    let agent = Agent::bind("127.0.0.1:0".parse().unwrap(), "public")
        .await
        .unwrap();
    agent.set_view(switch_view(2));
    let sys_name = [oid(oids::SYS_NAME)];
    // Long enough for the slowest machine to answer in. Nobody waits that long for silence:
    // where nobody is there to answer the clock is paused, and runs on to the timeout at once.
    let mut client = client(agent.local_addr(), v2c(), 30_000, 0).await;

    // Bound but not running: requests wait in the socket, unanswered.
    tokio::time::pause();
    assert!(matches!(
        client.get(&sys_name).await,
        Err(SnmpError::Timeout)
    ));
    tokio::time::resume();

    // Running: served — including nothing stale from the request that timed out.
    let server = tokio::spawn(agent.clone().run());
    assert_eq!(
        client.get(&sys_name).await.unwrap()[0].value,
        Value::from("lab-sw1")
    );

    // Aborted: silence again. The handle is still good for another run.
    server.abort();
    let _ = server.await;
    tokio::time::pause();
    assert!(matches!(
        client.get(&sys_name).await,
        Err(SnmpError::Timeout)
    ));
    tokio::time::resume();
    let server = tokio::spawn(agent.clone().run());
    assert_eq!(
        client.get(&sys_name).await.unwrap()[0].value,
        Value::from("lab-sw1")
    );
    server.abort();
}

#[tokio::test]
async fn ipv6_loopback() {
    // Not every build host has IPv6; skip quietly where it does not.
    let Ok(agent) = Agent::bind("[::1]:0".parse().unwrap(), "public").await else {
        eprintln!("no IPv6 loopback here: skipped");
        return;
    };
    agent.set_view(switch_view(3));
    let addr = agent.local_addr();
    assert!(addr.is_ipv6());
    let task = tokio::spawn(agent.run());
    let mut client = client(addr, v2c(), 1000, 0).await;
    let walked = client.walk(&oid(oids::IF_DESCR), usize::MAX).await.unwrap();
    assert_eq!(walked.len(), 3);
    task.abort();
}

/// Not a test of correctness but a yardstick: how long walks and tables of a large MIB take
/// against the in-crate agent on the loopback interface.
/// `cargo test -p nocturne-snmp --test loopback -- --ignored --nocapture`
#[tokio::test]
#[ignore = "timing report, run on demand"]
async fn large_table_timings() {
    const ROWS: u32 = 10_000;
    let columns: Vec<Oid> = [
        oids::IF_DESCR,
        oids::IF_OPER_STATUS,
        oids::IF_IN_OCTETS,
        oids::IF_HC_IN_OCTETS,
        oids::IF_ALIAS,
    ]
    .iter()
    .map(|column| oid(column))
    .collect();
    let mut view = View::new();
    for row in 1..=ROWS {
        view.insert(
            columns[0].child(row),
            Value::from(format!("TenGigabitEthernet1/0/{row}")),
        );
        view.insert(columns[1].child(row), Value::Integer(1));
        view.insert(columns[2].child(row), Value::Counter32(row));
        view.insert(
            columns[3].child(row),
            Value::Counter64(u64::from(row) << 20),
        );
        view.insert(
            columns[4].child(row),
            Value::from(format!("customer circuit {row}")),
        );
    }
    let objects = view.len();
    let running = Running::start(view).await;

    for (label, auth, max_repetitions, limit) in [
        ("v2c walk, max-repetitions 25 (default)", v2c(), 25, 65_507),
        ("v2c walk, max-repetitions 100", v2c(), 100, 65_507),
        (
            "v2c walk, max-repetitions 25, agent limited to 1472 octets",
            v2c(),
            25,
            1472,
        ),
        ("v1 walk (GETNEXT)", v1(), 25, 65_507),
    ] {
        running.agent.set_max_message_size(limit);
        let mut config = ClientConfig::new(running.addr(), auth);
        config.max_repetitions = max_repetitions;
        let mut client = Client::connect(config).await.unwrap();
        let started = Instant::now();
        let walked = client.walk(&oid("1.3.6.1"), usize::MAX).await.unwrap();
        let elapsed = started.elapsed();
        println!(
            "{label}: {} objects in {elapsed:.2?} ({:.0} objects/s)",
            walked.len(),
            walked.len() as f64 / elapsed.as_secs_f64()
        );
        assert!(walked.len() == objects || walked.len() == objects - ROWS as usize);
    }

    for (label, max_repetitions, limit) in [
        (
            "v2c table, 5 columns, max-repetitions 25 (default)",
            25,
            65_507,
        ),
        ("v2c table, 5 columns, max-repetitions 100", 100, 65_507),
        (
            "v2c table, 5 columns, agent limited to 1472 octets",
            25,
            1472,
        ),
    ] {
        running.agent.set_max_message_size(limit);
        let mut config = ClientConfig::new(running.addr(), v2c());
        config.max_repetitions = max_repetitions;
        let mut client = Client::connect(config).await.unwrap();
        let started = Instant::now();
        let table = client.table(&columns, usize::MAX).await.unwrap();
        let elapsed = started.elapsed();
        println!(
            "{label}: {} rows in {elapsed:.2?} ({:.0} rows/s)",
            table.len(),
            table.len() as f64 / elapsed.as_secs_f64()
        );
        assert_eq!(table.len(), ROWS as usize);
        assert!(table.values().all(|row| row.len() == 5));
    }
}

/// Whether this host will send a UDP datagram of `bytes` at all.
///
/// Linux's loopback carries a 64 KiB datagram; macOS refuses anything over
/// `net.inet.udp.maxdgram` — 9216 by default — with EMSGSIZE at the sender.
/// Asked by trying, because the limit is a sysctl and not worth reading.
async fn host_sends_datagram(bytes: usize) -> bool {
    let Ok(socket) = UdpSocket::bind("127.0.0.1:0").await else {
        return false;
    };
    let Ok(itself) = socket.local_addr() else {
        return false;
    };
    socket.send_to(&vec![0u8; bytes], itself).await.is_ok()
}

#[tokio::test]
async fn an_agent_shows_each_community_its_own_view() {
    let running = Running::start(switch_view(2)).await;
    let port = oid(oids::DOT1D_TP_FDB_PORT);
    let host = [0x00, 0x1b, 0x21, 0x00, 0x00, 0x09];
    running
        .agent
        .set_view_of("public@10", [(port.join(&host), Value::Integer(7))].into());
    let mut client = running.client(v2c()).await;
    assert!(client.walk(&port, 10).await.unwrap().is_empty());
    client.set_scope(Some(&nocturne_snmp::Scope {
        community_suffix: "@10".into(),
        ..Default::default()
    }));
    let walked = client.walk(&port, 10).await.unwrap();
    assert_eq!(walked.len(), 1);
    assert_eq!(walked[0].value, Value::Integer(7));
    assert!(
        client
            .walk(&oid(oids::IF_DESCR), 10)
            .await
            .unwrap()
            .is_empty(),
        "the other view is not mixed in"
    );
    // A community nobody was given is not answered, as before.
    client.set_scope(Some(&nocturne_snmp::Scope {
        community_suffix: "@11".into(),
        ..Default::default()
    }));
    assert!(matches!(
        client.get(&[oid(oids::SYS_NAME)]).await,
        Err(SnmpError::Timeout)
    ));
}
