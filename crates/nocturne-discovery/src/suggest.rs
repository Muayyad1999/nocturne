//! "Where should I start?" — the networks this machine is itself attached to.
//!
//! The first useful thing discovery can say, before the user has typed
//! anything, is which networks are within reach. That is read from this
//! machine's interfaces and routing table: in the desktop app it is the
//! operator's workstation, and in server mode it is the server, which the
//! result says plainly rather than pretending to know the user's own
//! networks.

use ipnet::IpNet;
use nocturne_app::{App, AppResult, NoParams, Router};
use serde::Serialize;

use crate::db;
use crate::model::{SuggestedGateway, SuggestedNetwork};
use crate::settings::{DiscoverySettings, MAX_HOSTS_LIMIT};
use crate::targets;

#[derive(Debug, Serialize)]
pub struct Suggestions {
    pub networks: Vec<SuggestedNetwork>,
    pub gateways: Vec<SuggestedGateway>,
    /// False in server mode: these are the server's networks, not the
    /// networks of the machine the browser is on.
    pub local: bool,
    /// The largest block a scan may cover under the current settings.
    pub max_hosts: u32,
}

pub async fn suggest(app: &App) -> AppResult<Suggestions> {
    let settings = DiscoverySettings::load(app)?;
    let probes = db::state(app).probes.get();
    let mut networks = Vec::new();
    for interface in probes.interfaces().await {
        if interface.is_loopback || !interface.is_up {
            continue;
        }
        for address in &interface.addresses {
            let Ok(net) = address.parse::<IpNet>() else {
                continue;
            };
            let block = net.trunc();
            let hosts = targets::host_count(&block);
            if !worth_sweeping(&block, hosts) {
                continue;
            }
            let cidr = block.to_string();
            if networks
                .iter()
                .any(|known: &SuggestedNetwork| known.cidr == cidr)
            {
                continue;
            }
            networks.push(SuggestedNetwork {
                needs_allow_public: !targets::is_internal(block.addr()),
                cidr,
                interface: interface.name.clone(),
                hosts,
                address: net.addr().to_string(),
                too_large: hosts > u64::from(settings.max_hosts),
            });
        }
    }
    networks.sort_by(|a, b| a.hosts.cmp(&b.hosts).then(a.cidr.cmp(&b.cidr)));

    let gateways = probes
        .gateways()
        .await
        .into_iter()
        .filter(|route| !route.gateway.is_empty())
        .map(|route| SuggestedGateway {
            address: route.gateway,
            interface: route.interface,
            destination: route.destination,
        })
        .collect();

    Ok(Suggestions {
        networks,
        gateways,
        local: app.local_access(),
        max_hosts: settings.max_hosts,
    })
}

/// Whether a network this machine is on is a place to start, whoever its
/// addresses belong to. Two are not, and nearly every machine has one of them:
/// a block of this machine's own address and no other (what a VPN hands out),
/// and an IPv6 link. No settings let a scan cover a /64, and unlike a large
/// IPv4 network, nobody can name the smaller part of it that is worth probing.
fn worth_sweeping(block: &IpNet, hosts: u64) -> bool {
    hosts > 1 && (block.addr().is_ipv4() || hosts <= u64::from(MAX_HOSTS_LIMIT))
}

pub fn register(router: &mut Router) {
    router.add("discovery.suggest", |app: App, _: NoParams| async move {
        suggest(&app).await
    });
}
