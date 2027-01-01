//! Devices as the user meets them: the configuration model and the command
//! lines (IOS-style network OS, end-host shell) layered on top of it.

pub(crate) mod cli;
pub(crate) mod config;
pub(crate) mod host;
pub(crate) mod hostcfg;
pub(crate) mod ios;
pub(crate) mod radio;
pub(crate) mod schedule;
