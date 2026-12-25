//! Booting: a device comes up by feeding its startup configuration through
//! the same command path a human would use.

use crate::api::NodeId;
use crate::device::ios::{IosShell, Mode, runcfg};
use crate::sim::World;
use crate::sim::fx::Fx;
use crate::sim::node::Node;

/// Apply configuration text line by line in global configuration mode.
/// Returns the lines that were rejected, with the device's response.
pub(crate) fn apply_lines(
    shell: &mut IosShell,
    node: &mut Node,
    fx: &mut Fx,
    text: &str,
) -> Vec<(String, String)> {
    let mut rejected = Vec::new();
    for line in text.lines() {
        let reply = shell.execute(node, fx, line);
        if reply.error {
            rejected.push((line.to_string(), reply.out));
        }
        // `end` leaves configuration mode; anything after it is not configuration.
        if !shell.in_config() {
            break;
        }
    }
    rejected
}

/// Load the node's startup configuration into its (factory-fresh) running one.
///
/// A device that took every line then holds that configuration in its own
/// writing, as after a save: otherwise the first look at a lab nobody has
/// touched finds each of its devices "not saved", because somebody wrote
/// `username admin secret …` in the lab file and the device answers with a
/// hash. One that refused a line goes on showing the text it was given: what
/// it runs is then not what it was told to start with, and that is for its
/// owner to see. The VLANs need nothing here, `vlan.dat` is written as each
/// one is made.
pub(crate) fn apply_startup(world: &mut World, id: NodeId) {
    world.with_node(id, |node, fx| {
        if let Some(text) = node.saved_config().map(str::to_string) {
            let mut shell = IosShell::automation(Mode::Config);
            node.booting = true;
            node.boot_errors = apply_lines(&mut shell, node, fx, &text);
            node.booting = false;
            if node.boot_errors.is_empty() {
                let shown = runcfg::render(node);
                // The common case after a save: nothing to keep twice.
                node.startup_shown = (node.startup.as_deref() != Some(&shown)).then_some(shown);
            }
        } else {
            node.boot_errors.clear();
        }
        node.unsaved = false;
        node.last_config_change = None;
        // Nothing done while loading the configuration is an event of its own.
        fx.events.clear();
        node.log.clear();
    });
}
