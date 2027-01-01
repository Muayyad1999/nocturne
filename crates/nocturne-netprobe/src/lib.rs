//! Active network probes and small servers: ping, traceroute, scans, DNS, TLS, NTP, TFTP, syslog, NetFlow.
//!
//! Every probe is an `async fn` on tokio that takes its timeouts explicitly and is cancel-safe:
//! dropping the future stops the work and releases its sockets. The servers ([`tftp`],
//! [`syslog`], [`flow`]) run until they are stopped or dropped. Results are plain serde types.
//!
//! [`finders`] ask a whole network who is there, [`traces`] ask one device what it is, both
//! without any login, and both give back the observations `nocturne-identify` works with.
//! [`manners`] says what neither of them ever does.

pub mod dns;
pub mod finders;
pub mod flow;
pub mod http;
pub mod local;
pub mod manners;
pub mod ntp;
pub mod ping;
pub mod sweep;
pub mod syslog;
pub mod tcp;
pub mod tftp;
pub mod tls;
pub mod traceroute;
pub mod traces;
pub mod whois;

mod error;
mod process;
mod sys;
mod util;

pub use error::ProbeError;
