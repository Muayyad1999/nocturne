//! Cross-cutting tests: the ones that need a whole app, a scheduler or a
//! listener on a socket. The narrower ones live next to the code they check.

mod acknowledging;
mod certificates;
mod check_definitions;
mod check_engines;
mod check_history;
mod check_watching;
mod checks;
mod counters;
mod delivery;
mod health;
mod ifindex;
mod lifecycle;
mod listeners;
mod live;
mod locked;
mod nobody_looks;
mod notifications;
mod only_cli;
mod owed;
mod polling;
mod port_errors;
mod profile_blocks;
mod qos;
mod routing;
mod rpc;
mod scheduling;
mod screens;
mod snmpd;
