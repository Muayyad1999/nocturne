//! Which devices a request is about, and how their configuration is written.

use std::collections::HashSet;
use std::sync::Arc;

use nocturne_app::inventory::{self, DeviceFilter};
use nocturne_app::model::Device;
use nocturne_app::{App, AppResult, profiles};
use nocturne_drivers::hier::Syntax;
use nocturne_drivers::profile::Platform;

use crate::outline;

/// A device together with the device type it is driven with.
#[derive(Clone, Debug)]
pub(crate) struct Target {
    pub device: Device,
    /// The device's own profile, or the one detection settled on. Empty when neither is known.
    pub profile: String,
}

impl Target {
    pub fn platform(&self, app: &App) -> Option<Arc<Platform>> {
        profiles::registry(app).get(&self.profile)
    }

    /// The configuration grammar, `flat` (no structure assumed) when the device type is unknown.
    pub fn syntax(&self, app: &App) -> Syntax {
        self.platform(app)
            .map_or(Syntax::Flat, |platform| platform.profile.config.syntax)
    }

    /// Whether the device has one configuration, which holds what is entered
    /// as soon as it is entered or committed: then nothing on it can be
    /// unsaved, and there is no second configuration to read.
    pub fn saves_itself(&self, app: &App) -> bool {
        self.platform(app).is_some_and(|platform| {
            let config = &platform.profile.config;
            !config.running.trim().is_empty() && config.startup.is_none() && config.save.is_empty()
        })
    }

    /// What the device is configured to do, and not how a command prints it:
    /// without what the device type ignores, comments and display lines. Two
    /// texts of one device that say the same are the same in this form.
    pub fn comparable(&self, app: &App, text: &str) -> String {
        let mut out = String::new();
        for (line, _) in self.comparable_lines(app, text) {
            out.push_str(&line);
            out.push('\n');
        }
        out
    }

    /// [`comparable`](Self::comparable), line by line, each with the number
    /// it has in `text`.
    pub fn comparable_lines(&self, app: &App, text: &str) -> Vec<(String, usize)> {
        let syntax = self.syntax(app);
        let Some(platform) = self.platform(app) else {
            return outline::canonical_lines(text, syntax);
        };
        // One line at a time, because what is dropped from a whole text takes
        // the numbers of everything below it along.
        let mut kept = String::with_capacity(text.len());
        for line in text.lines() {
            kept.push_str(platform.clean_config(line).trim_end_matches('\n'));
            kept.push('\n');
        }
        outline::canonical_lines(&kept, syntax)
    }

    /// The profile and those it extends, nearest first.
    pub fn profile_lineage(&self, app: &App) -> Vec<String> {
        let registry = profiles::registry(app);
        let mut lineage = vec![self.profile.clone()];
        let mut next = registry.get(&self.profile);
        while let Some(platform) = next {
            let Some(parent) = platform.profile.extends.clone() else {
                break;
            };
            // `extends` cannot loop in a loaded registry; stay finite even if it could.
            if lineage.contains(&parent) {
                break;
            }
            next = registry.get(&parent);
            lineage.push(parent);
        }
        lineage
    }
}

fn effective_profile(device: &Device, detected: Option<String>) -> String {
    if device.profile.is_empty() {
        detected.unwrap_or_default()
    } else {
        device.profile.clone()
    }
}

/// One device, by id, name or address.
pub(crate) fn target(app: &App, reference: &str) -> AppResult<Target> {
    let device = inventory::find(app, reference)?;
    let detected = if device.profile.is_empty() {
        inventory::state_of(app, &device.id)?.detected_profile
    } else {
        None
    };
    Ok(Target {
        profile: effective_profile(&device, detected),
        device,
    })
}

/// The devices a request names: those of `device_ids` (ids, names or
/// addresses) that also pass `filter`; every device passing `filter` when no
/// ids are given. In name order.
pub(crate) fn targets(
    app: &App,
    device_ids: Option<&[String]>,
    filter: Option<&DeviceFilter>,
) -> AppResult<Vec<Target>> {
    let wanted: Option<HashSet<String>> = device_ids
        .map(|ids| {
            ids.iter()
                .map(|id| inventory::find(app, id).map(|device| device.id))
                .collect::<AppResult<_>>()
        })
        .transpose()?;
    let everything = DeviceFilter::default();
    Ok(inventory::list(app, filter.unwrap_or(&everything))?
        .into_iter()
        .filter(|row| {
            wanted
                .as_ref()
                .is_none_or(|ids| ids.contains(&row.device.id))
        })
        .map(|row| Target {
            profile: effective_profile(&row.device, row.state.detected_profile),
            device: row.device,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[tokio::test]
    async fn a_line_keeps_its_number_whatever_is_left_out_above_it() {
        let lab = nocturne_app::testing::lab(nocturne_app::testing::builder(), &["SW1"]).await;
        let target = Target {
            profile: "cisco_ios".into(),
            ..target(&lab.app, "SW1").unwrap()
        };
        // The switch tunes the second line by itself, so it is nobody's change.
        let text = "hostname SW1\nntp clock-period 17208123\n!\ninterface Vlan1\n shutdown\n";
        assert_eq!(
            target.comparable_lines(&lab.app, text),
            [
                ("hostname SW1".to_string(), 1),
                ("interface Vlan1".to_string(), 4),
                (" shutdown".to_string(), 5),
            ]
        );
    }
}
