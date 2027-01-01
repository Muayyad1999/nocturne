//! Everything Nocturne needs to talk to a network device's CLI and make sense
//! of what comes back.
//!
//! * [`profile`] — device types are **data**: a YAML profile describes a
//!   platform's prompts, paging, config mode, safety policy and how to turn
//!   its `show` output into the normalised [`model`]. Adding a device type
//!   means adding a file, not code.
//! * [`session`] — drives an interactive CLI: login, prompts, paging,
//!   privileged and configuration mode, one command in, its output out.
//! * [`collect`] — runs a profile's collection steps over a session (or over
//!   recorded output) and maps the result onto the model, reporting what
//!   could not be collected instead of guessing.
//! * [`detect`] — works out which profile an unknown device needs, from SNMP,
//!   its banner, or a few harmless probe commands.
//! * [`web`] — the same for cameras and recorders, which have a maker's HTTP
//!   interface and no command line: checks such a file, writes its requests,
//!   reads the answers into the common words of [`camera`]. It sends nothing.
//! * [`term`] — cleans raw terminal bytes (escape sequences, backspaces,
//!   pager redraws) into plain text.
//! * [`typed`] — what of a text a console would not take as that text: keys,
//!   letters it cuts to seven bits, lines it cuts short. Asked before
//!   anything is typed.
//! * [`hier`] — parses configuration into a tree and computes the exact
//!   commands that turn one configuration into another.
//! * [`wording`] — one setting in two ways of writing it: what a device makes
//!   of a line that was typed.
//! * [`policy`] — classifies a command as read-only, state-changing,
//!   disruptive (it interrupts service while it runs) or dangerous before
//!   anything is sent.
//! * [`radio`] — what is particular to a platform's radios: which stacks it
//!   has, and what may be put into a command that is run for one radio.

pub mod camera;
pub mod collect;
pub mod detect;
pub mod expr;
pub mod hier;
pub mod ifname;
pub mod model;
pub mod parse;
pub mod policy;
pub mod profile;
pub mod radio;
pub mod session;
pub mod term;
pub mod typed;
pub mod vlan_lists;
pub mod web;
pub mod wording;
