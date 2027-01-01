//! Asking one agent, one request at a time, and knowing what the answer is
//! worth.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use nocturne_drivers::collect::StepReport;
use nocturne_drivers::model::Kind;
use nocturne_snmp::{Oid, Scope, SnmpError, TableWalk, Value, WalkEnd, WalkedRow, names, oids};
use tokio::time::Instant;

use super::session::{self, SnmpState, Target};
use crate::app::App;
use crate::error::AppResult;
use crate::inventory;
use crate::model::Device;

/// How long the tables of one kind may take together. An agent that needs a
/// second for every page of a table of thirty thousand rows would be asked
/// for half an hour, and by the end the first rows would describe another
/// network.
pub const PATIENCE: Duration = Duration::from_secs(300);
/// The most one table may weigh. What bounds a table is its number of rows,
/// but a row may be sixty kilobytes long if an agent wants it so.
const MOST_OCTETS: usize = 32 * 1024 * 1024;

/// How many tables in a row an agent may say nothing about while it answers
/// for its clock. One that it does not get along with costs the kind it is
/// of; after this many it is taken for an agent that answers for nothing.
const MUTE_TABLES: u32 = 3;
/// How many rows [`Agent::glance`] looks at.
const A_PAGE: usize = 25;

/// Why something could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The agent did not answer, however little it was asked for.
    Silent(String),
    /// The agent answered and what it said is not the whole of it, or is no
    /// answer to the question.
    Bad(String),
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Trouble::Silent(message) | Trouble::Bad(message) => f.write_str(message),
        }
    }
}

impl Trouble {
    /// The same, saying what was asked for.
    pub fn about(self, what: &str) -> Trouble {
        match self {
            Trouble::Silent(message) => Trouble::Silent(format!("{what}: {message}")),
            Trouble::Bad(message) => Trouble::Bad(format!("{what}: {message}")),
        }
    }
}

pub type Asked<T> = Result<T, Trouble>;

/// One row of a table that was read to its end.
pub struct Row<const N: usize> {
    pub index: Vec<u32>,
    pub cells: [Option<Value>; N],
}

impl<const N: usize> Row<N> {
    /// A cell as a number that counts or enumerates something.
    pub fn number(&self, column: usize) -> Option<u32> {
        self.cells[column]
            .as_ref()?
            .as_u64()
            .and_then(|number| u32::try_from(number).ok())
    }

    pub fn text(&self, column: usize) -> Option<String> {
        super::text::line(self.cells[column].as_ref()?)
    }

    /// The index as one number, for a table that is indexed by one.
    pub fn one(&self) -> Option<u32> {
        match self.index.as_slice() {
            [only] => Some(*only),
            _ => None,
        }
    }
}

/// One device's agent.
pub struct Agent {
    app: App,
    /// As it was when the read began.
    device: Device,
    sessions: Arc<SnmpState>,
    target: Target,
    patience: Duration,
    /// What is being read now, for the reports, and until when.
    kind: Kind,
    until: Instant,
    /// How many tables in a row it has said nothing about.
    mute: u32,
    /// What was walked, in the form a CLI collection reports its commands.
    pub steps: Vec<StepReport>,
}

impl Agent {
    pub fn of(app: &App, device: &Device) -> AppResult<Agent> {
        Ok(Agent {
            app: app.clone(),
            device: device.clone(),
            sessions: app.state::<SnmpState>(),
            target: session::target(app, device)?,
            patience: PATIENCE,
            kind: Kind::Facts,
            until: Instant::now() + PATIENCE,
            mute: 0,
            steps: Vec::new(),
        })
    }

    /// Give up on a kind after this long.
    pub fn patience(mut self, patience: Duration) -> Agent {
        self.patience = patience;
        self.until = Instant::now() + patience;
        self
    }

    /// What is asked from here on is asked for this kind, and its time starts.
    pub fn begin(&mut self, kind: Kind) {
        self.kind = kind;
        self.until = Instant::now() + self.patience;
    }

    /// The device's one session, for as long as the lease is held: long
    /// enough for one request, so that a poll that is due in the middle of a
    /// long table waits for a page and not for the table.
    async fn lease(&self) -> Asked<session::Lease> {
        let lease = self
            .sessions
            .acquire(&self.device.id, &self.target, self.sessions.timeout())
            .await
            .map_err(trouble)?;
        // Asked with the session in hand: whoever deletes the device after
        // this drops the session too.
        self.still_wanted().map_err(Trouble::Bad)?;
        Ok(lease)
    }

    /// Whether this is still a read of the device the inventory has, and if
    /// not, why. A long table takes minutes, in which somebody may delete the
    /// device, switch SNMP off for it, or find out that its address is
    /// another switch's.
    pub fn still_wanted(&self) -> Result<(), String> {
        let changed = match inventory::get(&self.app, &self.device.id) {
            Ok(now) if !now.monitor.snmp => "SNMP was switched off for the device",
            Ok(now)
                if (&now.address, now.monitor.snmp_port)
                    != (&self.device.address, self.device.monitor.snmp_port) =>
            {
                "the device was given another address"
            }
            Ok(_) => return Ok(()),
            Err(_) => {
                self.sessions.forget(&self.device.id);
                "the device was deleted"
            }
        };
        Err(format!("{changed} while it was being read"))
    }

    /// Single objects, each `None` where the agent does not have it.
    pub async fn get<const N: usize>(&mut self, wanted: [&str; N]) -> Asked<[Option<Value>; N]> {
        let oids = wanted.map(session::oid);
        let mut lease = self.lease().await?;
        let answers = match lease.session().get_each(&oids).await {
            Ok(answers) => answers,
            Err(message) => {
                lease.discard();
                return Err(trouble(message));
            }
        };
        answers
            .try_into()
            .map_err(|_| Trouble::Bad("the agent did not answer every object asked for".into()))
    }

    /// Whether the agent has any of these objects.
    pub async fn has_any<const N: usize>(&mut self, objects: [&str; N]) -> Asked<bool> {
        Ok(self.get(objects).await?.iter().any(Option::is_some))
    }

    /// A table, read to its end. One that was cut short — by the agent, by
    /// the limit or by the clock — is an error, never a short table.
    pub async fn table<const N: usize>(
        &mut self,
        columns: [&str; N],
        limit: usize,
    ) -> Asked<Vec<Row<N>>> {
        self.table_in(None, columns, limit).await
    }

    /// The same, from another of the agent's instances of the MIB.
    pub async fn table_in<const N: usize>(
        &mut self,
        scope: Option<&Scope>,
        columns: [&str; N],
        limit: usize,
    ) -> Asked<Vec<Row<N>>> {
        let oids = columns.map(session::oid);
        self.walked(scope, &oids, limit).await.map(rows)
    }

    /// The same, for columns that a profile names.
    pub async fn columns(&mut self, columns: &[Oid], limit: usize) -> Asked<Vec<WalkedRow>> {
        self.walked(None, columns, limit).await
    }

    /// A walk, reported.
    async fn walked(
        &mut self,
        scope: Option<&Scope>,
        columns: &[Oid],
        limit: usize,
    ) -> Asked<Vec<WalkedRow>> {
        let started = Instant::now();
        let name = columns.first().map(object_name).unwrap_or_default();
        let read = self.walk(scope, columns, limit).await;
        self.steps.push(StepReport {
            kind: self.kind,
            command: match scope {
                None => format!("snmpwalk {name}"),
                Some(scope) => format!("snmpwalk {name} ({})", scope.context_name),
            },
            ok: read.is_ok(),
            rows: read.as_ref().map(Vec::len).unwrap_or_default(),
            error: read.as_ref().err().map(Trouble::to_string),
            elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            skipped: false,
        });
        read.map_err(|trouble| trouble.about(&name))
    }

    /// The first rows of a table: enough to see whether there is anything in
    /// it, and no claim that this is all.
    pub async fn glance<const N: usize>(&mut self, columns: [&str; N]) -> Asked<Vec<Row<N>>> {
        let oids = columns.map(session::oid);
        let name = oids.first().map(object_name).unwrap_or_default();
        let mut walk = new_walk(&oids, A_PAGE)?;
        loop {
            let more = self.step(None, &mut walk).await;
            if !more.map_err(|trouble| trouble.about(&name))? {
                return Ok(rows(walk.into_rows()));
            }
        }
    }

    /// Which of these columns have anything in them, whichever tables they
    /// are of. A request for every few of them: an agent in a small switch
    /// need not take a longer one than the tables themselves are asked with.
    pub async fn have_rows(&mut self, columns: &[Oid]) -> Asked<Vec<bool>> {
        const AT_ONCE: usize = 10;
        let mut have = Vec::with_capacity(columns.len());
        for columns in columns.chunks(AT_ONCE) {
            let mut walk = new_walk(columns, 1)?;
            while self.step(None, &mut walk).await? {}
            have.extend(walk.ends().iter().map(|end| *end == Some(WalkEnd::Limit)));
        }
        Ok(have)
    }

    async fn walk(
        &mut self,
        scope: Option<&Scope>,
        columns: &[Oid],
        limit: usize,
    ) -> Asked<Vec<WalkedRow>> {
        let mut walk = new_walk(columns, limit)?;
        while self.step(scope, &mut walk).await? {
            if walk.octets() > MOST_OCTETS {
                return Err(Trouble::Bad(format!(
                    "the agent has sent more than {} MB for one table, so it was not kept",
                    MOST_OCTETS / (1024 * 1024)
                )));
            }
        }
        match walk.cut_short() {
            None => Ok(walk.into_rows()),
            Some(end) => {
                let read = walk.read();
                Err(Trouble::Bad(match end {
                    WalkEnd::Limit => format!(
                        "there are more than the {limit} rows one read takes, so the table was not kept"
                    ),
                    WalkEnd::Repeated(oid) => format!(
                        "after {read} rows the agent gave {} a second time and would have gone round in circles",
                        names::describe(&oid).unwrap_or_else(|| oid.to_string())
                    ),
                    WalkEnd::Silent | WalkEnd::Complete => {
                        format!("the agent stopped in the middle of the table, after {read} rows")
                    }
                }))
            }
        }
    }

    /// One request of a walk, with the device's session for just as long.
    /// `true` while there is more to ask for.
    async fn step(&mut self, scope: Option<&Scope>, walk: &mut TableWalk) -> Asked<bool> {
        let mut is_there = None;
        loop {
            if Instant::now() >= self.until {
                return Err(Trouble::Bad(format!(
                    "the agent was not finished after {} s, having given {} rows of this table, which is longer than it is waited for",
                    self.patience.as_secs(),
                    walk.read()
                )));
            }
            let mut lease = self.lease().await?;
            lease.session().set_scope(scope);
            let error = match lease.session().step(walk).await {
                Ok(more) => {
                    self.mute = 0;
                    return Ok(more);
                }
                Err(error) => error,
            };
            if !matches!(error, SnmpError::Timeout) {
                lease.discard();
            }
            drop(lease);
            let error = match error {
                SnmpError::Timeout => error,
                SnmpError::Io(_) => return Err(silence(walk, &error)),
                other => return Err(Trouble::Bad(other.to_string())),
            };
            // Nothing at all from an agent that is there: it may not be able
            // to answer for these columns together (RouterOS, for some of
            // Q-BRIDGE-MIB).
            if walk.read() == 0 && is_there.is_none() {
                is_there = Some(self.is_there().await);
                if is_there == Some(true) && walk.ask_one_by_one() {
                    continue;
                }
            }
            // A page that takes the agent too long to put together: a
            // smaller one, from where the walk stands.
            if walk.ask_for_less() {
                continue;
            }
            return Err(if is_there == Some(false) {
                silence(walk, &error)
            } else {
                self.fell_silent(walk, &error).await
            });
        }
    }

    /// Whether the agent answers the one question every agent can answer.
    async fn is_there(&self) -> bool {
        let Ok(mut lease) = self.lease().await else {
            return false;
        };
        let clock = [session::oid(oids::SYS_UP_TIME)];
        let answers = lease.session().get_each(&clock).await.is_ok();
        if !answers {
            lease.discard();
        }
        answers
    }

    /// What it means that there was no answer to a walk, however little it
    /// asked for: that this table cannot be had of the agent, or that the
    /// agent is gone, and need not be asked for the tables after it.
    async fn fell_silent(&mut self, walk: &TableWalk, error: &SnmpError) -> Trouble {
        self.mute += 1;
        if self.mute >= MUTE_TABLES || !self.is_there().await {
            return silence(walk, error);
        }
        Trouble::Bad(match walk.read() {
            0 => format!(
                "the agent does not answer when it is asked for this table, although it answers for others ({error})"
            ),
            read => format!(
                "the agent stopped answering after {read} rows of this table, although it answers for others ({error})"
            ),
        })
    }
}

/// An agent that does not answer.
fn silence(walk: &TableWalk, error: &SnmpError) -> Trouble {
    Trouble::Silent(match walk.read() {
        0 => format!("the agent did not answer ({error})"),
        read => format!("the agent stopped answering after {read} rows ({error})"),
    })
}

fn new_walk(columns: &[Oid], limit: usize) -> Asked<TableWalk> {
    TableWalk::new(columns, limit).map_err(|error| Trouble::Bad(error.to_string()))
}

/// Walked rows, with as many cells as columns were asked for.
fn rows<const N: usize>(walked: Vec<WalkedRow>) -> Vec<Row<N>> {
    walked
        .into_iter()
        .filter_map(|row| {
            Some(Row {
                index: row.index,
                cells: row.cells.try_into().ok()?,
            })
        })
        .collect()
}

fn object_name(oid: &Oid) -> String {
    names::describe(oid).unwrap_or_else(|| oid.to_string())
}

/// An error of a session, which gives its errors as text: whether the agent
/// said something or nothing is told by how the engine words the two ways of
/// getting no answer.
fn trouble(message: String) -> Trouble {
    let nothing = message == SnmpError::Timeout.to_string() || message.starts_with("I/O error");
    if nothing {
        Trouble::Silent(format!("the agent did not answer ({message})"))
    } else {
        Trouble::Bad(message)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::testing::snmp::{Mib, Network, device};

    #[test]
    fn no_answer_is_told_from_an_answer_that_is_an_error() {
        let refused = std::io::Error::from(std::io::ErrorKind::ConnectionRefused);
        for silent in [SnmpError::Timeout, SnmpError::Io(refused)] {
            assert!(matches!(trouble(silent.to_string()), Trouble::Silent(_)));
        }
        let agent = SnmpError::Auth("wrong digest".into());
        assert!(matches!(trouble(agent.to_string()), Trouble::Bad(_)));
    }

    #[tokio::test]
    async fn waiting_for_the_devices_turn_does_not_use_up_the_agents_time() {
        let app = crate::testing::builder().build();
        let network = Network::of(&app);
        let mut mib = Mib::named("SW1", "Synthetic switch");
        mib.port(1, "Gi0/1", "GigabitEthernet0/1");
        let _host = network.host("10.0.0.2", &mib).await;
        let id = device(&app, "SW1", "10.0.0.2", json!({"profile": "generic"})).await;
        let known = inventory::get(&app, &id).unwrap();
        let patience = Duration::from_secs(2);
        let agent = Agent::of(&app, &known).unwrap().patience(patience);
        // Somebody else's read of a long table comes first.
        tokio::time::sleep(patience + Duration::from_millis(100)).await;
        let make = super::super::Make::of(None);
        let kinds = [Kind::Interfaces];
        let read = super::super::read_from(agent, Default::default(), make, false, &kinds)
            .await
            .unwrap();
        let interfaces = read.snapshot.interfaces.expect("it was asked");
        assert_eq!(interfaces[0].name, "Gi0/1", "{:?}", read.snapshot.problems);
    }

    /// An agent that refuses everything, and how often it was called.
    #[derive(Default)]
    struct Refusing {
        opened: std::sync::atomic::AtomicUsize,
    }

    #[async_trait::async_trait]
    impl session::SnmpTransport for Refusing {
        async fn open(
            &self,
            _: std::net::SocketAddr,
            _: nocturne_snmp::Auth,
            _: Duration,
        ) -> Result<Box<dyn session::SnmpSession>, String> {
            self.opened
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(Box::new(Refused))
        }
    }

    struct Refused;

    #[async_trait::async_trait]
    impl session::SnmpSession for Refused {
        async fn get(&mut self, _: &[Oid]) -> Result<Vec<nocturne_snmp::VarBind>, String> {
            Err(SnmpError::Timeout.to_string())
        }
        async fn table(&mut self, _: &[Oid], _: usize) -> Result<Vec<session::TableRow>, String> {
            Err(SnmpError::Timeout.to_string())
        }
        fn supports_counter64(&self) -> bool {
            true
        }
    }

    #[tokio::test]
    async fn a_session_that_failed_is_not_asked_again() {
        let app = crate::testing::builder().build();
        let id = device(&app, "SW1", "10.0.0.2", json!({"profile": "generic"})).await;
        let agents = Arc::new(Refusing::default());
        app.state::<SnmpState>().set_transport(agents.clone());
        let known = inventory::get(&app, &id).unwrap();
        let mut agent = Agent::of(&app, &known).unwrap();
        let opened = || agents.opened.load(std::sync::atomic::Ordering::SeqCst);
        // After an agent was replaced or restarted, an SNMPv3 session would
        // go on speaking to the one that was there before.
        for times in 1..=2 {
            assert!(agent.table([oids::SYS_NAME], 10).await.is_err());
            assert_eq!(opened(), 2 * times - 1);
            assert!(agent.get([oids::SYS_NAME]).await.is_err());
            assert_eq!(opened(), 2 * times);
        }
    }

    #[tokio::test]
    async fn a_table_of_enormous_rows_is_given_up_before_it_fills_the_memory() {
        let app = crate::testing::builder().build();
        let network = Network::of(&app);
        let mut mib = Mib::named("SW1", "Synthetic switch");
        let long = "x".repeat(8_000);
        let enough = u32::try_from(MOST_OCTETS / long.len()).unwrap();
        for index in 1..=enough + 100 {
            mib.cell(oids::IF_ALIAS, &[index], long.as_str());
        }
        let _host = network.host("10.0.0.2", &mib).await;
        let id = device(&app, "SW1", "10.0.0.2", json!({"profile": "generic"})).await;
        let known = inventory::get(&app, &id).unwrap();
        let mut agent = Agent::of(&app, &known).unwrap();
        let read = agent.table([oids::IF_ALIAS], 100_000).await;
        let Err(Trouble::Bad(error)) = read.map(|rows| rows.len()) else {
            panic!("it was kept");
        };
        assert!(error.contains("more than 32 MB"), "{error}");
    }

    #[tokio::test]
    async fn after_a_table_of_one_vlan_the_switch_itself_is_asked_again() {
        let app = crate::testing::builder().build();
        let network = Network::of(&app);
        let host = network.host("10.0.0.2", &Mib::named("SW1", "")).await;
        let of_vlan = format!("{}@7", crate::testing::snmp::COMMUNITY);
        host.show_as(&of_vlan, &Mib::named("VLAN 7", ""));
        let id = device(&app, "SW1", "10.0.0.2", json!({"profile": "generic"})).await;
        let known = inventory::get(&app, &id).unwrap();
        let mut agent = Agent::of(&app, &known).unwrap();
        let scope = Scope {
            community_suffix: "@7".into(),
            context_name: "vlan-7".into(),
        };
        let column = [oids::SYS_NAME.trim_end_matches(".0")];
        let rows = agent.table_in(Some(&scope), column, 10).await.unwrap();
        assert_eq!(rows[0].text(0).as_deref(), Some("VLAN 7"));
        // A poll that is next to use the session knows nothing of VLANs.
        let [name] = agent.get([oids::SYS_NAME]).await.unwrap();
        assert_eq!(name.and_then(|name| name.as_text()).as_deref(), Some("SW1"));
    }
}
