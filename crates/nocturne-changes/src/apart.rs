//! Configuration a device keeps apart from the one it prints.
//!
//! The pipeline knows a device by its running configuration: what a change
//! will do is predicted from it, whether it did is checked against it, and
//! undoing it goes back to it. A Cisco switch says nothing of its VLANs there
//! unless it is in VTP transparent mode, and the mode of a switch nobody has
//! set is another one. Taken for all there is, that configuration
//!
//! * lacked every VLAN a change made, so each such change failed its check and
//!   was rolled back;
//! * had not had the VLAN before either, so rolling back removed it — also one
//!   that had been there all along, with the ports in it;
//! * looked the same without a VLAN that a change removed, so a rollback put
//!   everything else back and reported the device as it was.
//!
//! What a device keeps apart is data of its type (`config.apart`). Where a
//! change is about it and the device does not print it, it is read by its
//! collector as well, and from planning to undoing the change is about the two
//! together. What is stored as a version stays what the device printed.

use std::collections::BTreeSet;

use nocturne_app::connect::Cli;
use nocturne_app::{App, profiles};
use nocturne_drivers::collect::{Collector, Runner};
use nocturne_drivers::hier::{self, ConfigTree};
use nocturne_drivers::profile::Platform;
use nocturne_drivers::session::{CliSession, DriverError};

use crate::apply::session_lost;
use crate::model::{Intent, Plan};
use crate::plan::predict;

/// What a device runs, as far as one change needs to know it.
pub struct Running {
    /// Its running configuration, as it prints it.
    pub printed: String,
    /// What it keeps apart, the way its configuration would have it. `None`
    /// where the change is not about that, or the device prints it.
    pub apart: Option<String>,
}

impl Running {
    pub fn whole(&self) -> String {
        whole(&self.printed, self.apart.as_deref())
    }
}

/// A configuration with what the device keeps apart from it.
pub fn whole(printed: &str, apart: Option<&str>) -> String {
    match apart {
        Some(apart) if !apart.is_empty() => {
            let body = printed.trim_end();
            match body.strip_suffix("\nend") {
                Some(body) => format!("{body}\n{apart}end\n"),
                None => format!("{body}\n{apart}"),
            }
        }
        _ => printed.to_string(),
    }
}

/// Typed lines with those that open such a section written as the device reads
/// them: `no vlan  30` removes VLAN 30, and was a line about nothing here.
pub fn as_read(platform: &Platform, lines: Vec<String>) -> Vec<String> {
    lines
        .into_iter()
        .map(|line| {
            if platform.is_apart(line.trim()) {
                line.split_whitespace().collect::<Vec<_>>().join(" ")
            } else {
                line
            }
        })
        .collect()
}

/// The same of a configuration, where only a line that is not indented opens a
/// section.
pub fn config_as_read(platform: &Platform, config: &str) -> String {
    let lines = config.lines().map(|line| {
        if line.starts_with(char::is_whitespace) {
            line.to_string()
        } else {
            as_read(platform, vec![line.to_string()]).remove(0)
        }
    });
    let mut out = lines.collect::<Vec<_>>().join("\n");
    if config.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// The first line of a change about a section that every such device has and no
/// configuration speaks of.
pub fn fixed(platform: &Platform, commands: &[String]) -> Option<String> {
    hier::one_vlan_at_a_time(commands)
        .into_iter()
        .map(|line| line.trim().to_string())
        .find(|line| platform.is_fixed(line))
}

/// The configuration a device is to have exactly, with what it prints now and
/// `config` does not say: `None` where `config` says all there is to say.
///
/// A switch that is set to print its VLANs prints every one it has. In a
/// configuration from before that they are not none, they are unknown; taken
/// for none, going back to it removed them all.
pub fn with_untold(
    platform: &Platform,
    config: &str,
    apart: Option<&str>,
    running: &str,
) -> Option<String> {
    if apart.is_some() || platform.prints_apart(config) || !platform.prints_apart(running) {
        return None;
    }
    // Where the lines that decide whether they are printed are the same, they
    // would have been.
    let decided = |text: &str| -> BTreeSet<String> {
        text.lines()
            .filter(|line| platform.moves_apart(line))
            .map(|line| line.trim().to_string())
            .collect()
    };
    if decided(config) == decided(running) {
        return None;
    }
    let mut kept = ConfigTree::parse(running, platform.profile.config.syntax);
    kept.roots
        .retain(|section| platform.prints_apart(&section.text));
    Some(whole(config, Some(&kept.render())))
}

/// A printed configuration without what the device may keep apart.
pub fn without(platform: &Platform, printed: &str) -> String {
    let mut rest = ConfigTree::parse(printed, platform.profile.config.syntax);
    rest.roots
        .retain(|section| !platform.prints_apart(&section.text));
    rest.render()
}

/// Whether a change is about something the device may keep apart.
pub fn intended(platform: &Platform, intent: &Intent) -> bool {
    match intent {
        Intent::Lines { lines } => lines.iter().any(|line| platform.is_apart(line.trim())),
        // A section's own lines are indented: only what opens one counts.
        Intent::Intended { config, apart, .. } => {
            apart.is_some() || config.lines().any(|line| platform.is_apart(line))
        }
    }
}

/// The same of a plan. One made before plans said so is asked by its lines.
pub fn planned(platform: &Platform, plan: &Plan) -> bool {
    plan.apart.is_some()
        || plan
            .commands
            .iter()
            .chain(&plan.rollback)
            .any(|line| platform.is_apart(line.trim()))
}

/// The first line of a change to such a section that what is read of it says
/// nothing about, and the section. Whether the line was there before is not
/// known, and whether it is there afterwards would not be.
pub fn unseen<'a>(platform: &Platform, commands: &'a [String]) -> Option<(&'a str, &'a str)> {
    let syntax = platform.profile.config.syntax;
    let mut section = None;
    for line in commands.iter().map(|line| line.trim()) {
        if hier::opens_section(line, syntax)
            || hier::is_global(line, syntax)
            || matches!(line, "exit" | "quit" | "end")
        {
            section = platform.prints_apart(line).then_some(line);
        } else if let Some(section) = section
            && !platform.shows_apart(line)
        {
            return Some((line, section));
        }
    }
    None
}

/// The configuration a finished change left (`printed`), with what the device
/// keeps apart as the change left that: the plan has what there was before,
/// and what the commands make of it was checked when they were applied.
pub fn left_by(platform: &Platform, printed: String, plan: &Plan) -> String {
    let before = plan.apart.as_deref();
    let Some(before) = before.filter(|_| !platform.prints_apart(&printed)) else {
        return printed;
    };
    let (mut left, _) = predict(before, &plan.commands, platform.profile.config.syntax);
    left.roots
        .retain(|section| platform.prints_apart(&section.text));
    whole(&printed, Some(&left.render()))
}

/// Read what the device runs, `about` saying whether what it keeps apart
/// matters. When that cannot be read the whole read has failed: without it the
/// running configuration would again pass for all there is.
pub async fn read(app: &App, cli: &mut Cli, about: bool) -> Result<Running, DriverError> {
    let printed = cli.session().fetch_config(false).await?;
    let platform = cli.platform.clone();
    let apart = match &platform.profile.config.apart {
        Some(spec) if about && !platform.prints_apart(&printed) => {
            let kind = spec.collect.ok_or_else(|| {
                DriverError::Unsupported(format!(
                    "the `{}` profile does not say how to read the {} of a device",
                    platform.id(),
                    spec.what
                ))
            })?;
            let mut session = Watched {
                session: cli.session(),
                lost: None,
            };
            let expressions = profiles::expressions(app);
            let snapshot = Collector::new(expressions.clone())
                .collect(&mut session, &platform, &[kind])
                .await;
            if let Some(lost) = session.lost {
                return Err(lost);
            }
            let unread = |why: String| {
                DriverError::Unsupported(format!(
                    "`{}` shows no {} in its running configuration, and they could not be read on their own ({why}): without them this can be neither checked nor undone",
                    cli.device.name, spec.what
                ))
            };
            // Part of them is not enough: one that is missing here would pass
            // for one the device does not have.
            if let Some(problem) = snapshot.problems_for(kind).next() {
                return Err(unread(problem.message.clone()));
            }
            let rows = snapshot.rows(kind).unwrap_or_default();
            Some(platform.write_apart(&rows, &expressions).map_err(unread)?)
        }
        _ => None,
    };
    Ok(Running { printed, apart })
}

/// A session under a collector, which reports what it could not read in words:
/// that the session is gone is kept, because a change then has to be finished
/// another way.
struct Watched<'a> {
    session: &'a mut CliSession,
    lost: Option<DriverError>,
}

#[async_trait::async_trait]
impl Runner for Watched<'_> {
    async fn run(&mut self, command: &str) -> Result<String, DriverError> {
        match Runner::run(self.session, command).await {
            Err(err) if session_lost(&err) => {
                let words = err.to_string();
                self.lost.get_or_insert(err);
                Err(DriverError::Channel(words))
            }
            result => result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept_apart_goes_before_the_end_of_the_configuration() {
        let printed = "hostname SW1\ninterface Gi0/1\n shutdown\nend\n";
        assert_eq!(
            whole(printed, Some("vlan 30\n name printers\n")),
            "hostname SW1\ninterface Gi0/1\n shutdown\nvlan 30\n name printers\nend\n"
        );
        assert_eq!(
            whole("hostname SW1\n", Some("vlan 30\n")),
            "hostname SW1\nvlan 30\n"
        );
        for nothing in [None, Some("")] {
            assert_eq!(whole(printed, nothing), printed);
        }
    }
}
