// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Notices when the kernel reports overcurrent in a USB port. It only reads: the
//! kernel already cuts the power if it must.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use interpres_client::Bridge;

/// The counters of every port, compared with the last time.
pub struct Ports {
    sysfs: PathBuf,
    counts: BTreeMap<String, Counter>,
}

struct Counter {
    count: u32,
    /// The other half of a USB 3 connector, which belongs to another hub.
    peer: Option<String>,
}

/// More overcurrent in a port than the last time.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Overcurrent {
    /// The name that a device in that port has, such as `1-2`.
    pub port: String,
    pub events: u32,
    /// Connected to the same hub. Many hubs report for all their ports together,
    /// so any of them may be affected, and none is known to be the cause.
    pub bridges: Vec<String>,
}

impl Ports {
    /// Starts from the present counters: what happened before does not matter.
    #[must_use]
    pub fn new(sysfs: impl Into<PathBuf>) -> Self {
        let sysfs = sysfs.into();
        let counts = read(&sysfs);
        Self { sysfs, counts }
    }

    /// Looks again and returns what is new.
    pub fn refresh(&mut self, bridges: &[Bridge]) -> Vec<Overcurrent> {
        let now = read(&self.sysfs);
        let mut found = Vec::new();
        for (port, Counter { count, peer }) in &now {
            // A hub that was not there starts from zero. A lower number is another
            // hub in the same place.
            let before = self.counts.get(port).map(|before| before.count);
            let events = count - before.filter(|before| before <= count).unwrap_or_default();
            if events > 0 {
                let neighbor = |bridge: &&Bridge| {
                    is_in_hub_of(&bridge.port, port)
                        || peer
                            .as_ref()
                            .is_some_and(|peer| is_in_hub_of(&bridge.port, peer))
                };
                let bridges = bridges.iter().filter(neighbor).map(|b| b.id.clone());
                found.push(Overcurrent {
                    port: port.clone(),
                    events,
                    bridges: bridges.collect(),
                });
            }
        }
        self.counts = now;
        found
    }
}

/// Whether a device is in the hub that has `port`, even through other hubs.
fn is_in_hub_of(device: &str, port: &str) -> bool {
    let end = port.rfind(['-', '.']).map_or(0, |at| at + 1);
    device.starts_with(&port[..end])
}

/// Reads every counter. A hub without them is not an error: many do not report.
fn read(sysfs: &Path) -> BTreeMap<String, Counter> {
    let mut counts = BTreeMap::new();
    let entries = |path: &Path| fs::read_dir(path).into_iter().flatten().flatten();
    // The ports are in the interface of each hub, such as `1-0:1.0`.
    let interfaces = entries(&sysfs.join("bus/usb/devices"));
    for interface in interfaces.filter(|e| e.file_name().to_string_lossy().contains(':')) {
        for entry in entries(&interface.path()) {
            let Some(port) = entry.file_name().to_str().and_then(device_of) else {
                continue;
            };
            let text = fs::read_to_string(entry.path().join("over_current_count"));
            let Some(count) = text.ok().and_then(|text| text.trim().parse().ok()) else {
                continue;
            };
            let peer = fs::read_link(entry.path().join("peer")).ok();
            let peer = peer.and_then(|peer| device_of(peer.file_name()?.to_str()?));
            counts.insert(port, Counter { count, peer });
        }
    }
    counts
}

/// The name that a device in a port has: `1-2` in `usb1-port2`, and `1-2.3` in
/// `1-2-port3`.
fn device_of(port: &str) -> Option<String> {
    let (hub, number) = port.rsplit_once("-port")?;
    Some(match hub.strip_prefix("usb") {
        Some(bus) => format!("{bus}-{number}"),
        None => format!("{hub}.{number}"),
    })
}

#[cfg(test)]
mod tests {
    use interpres_testing::Sysfs;

    use super::*;
    use crate::discovery::Registry;

    fn bridges(sysfs: &Sysfs) -> Vec<Bridge> {
        let mut registry = Registry::new(sysfs.path());
        registry.refresh();
        registry.bridges()
    }

    #[test]
    fn only_new_events_count() {
        let sysfs = Sysfs::new();
        sysfs.plug_mcp2221("1-2", Some("0001"), 8);
        sysfs.overcurrent("usb1", 2, 5);
        sysfs.overcurrent("usb2", 1, 0);
        let mut ports = Ports::new(sysfs.path());
        let bridges = bridges(&sysfs);
        assert_eq!(ports.refresh(&bridges), [], "it was before the start");
        sysfs.overcurrent("usb1", 2, 7);
        let expected = Overcurrent {
            port: "1-2".into(),
            events: 2,
            bridges: vec!["mcp2221-0001".into()],
        };
        assert_eq!(ports.refresh(&bridges), [expected]);
        assert_eq!(ports.refresh(&bridges), []);
        sysfs.overcurrent("usb2", 1, 1);
        let found = ports.refresh(&bridges);
        assert_eq!(found[0].port, "2-1");
        assert_eq!(found[0].bridges, [""; 0], "it is in another hub");
    }

    #[test]
    fn every_bridge_of_the_hub_may_be_affected() {
        let sysfs = Sysfs::new();
        sysfs.plug_mcp2221("1-4.1", Some("0001"), 8);
        sysfs.plug_cp2112("1-4.2", Some("0002"), 9);
        sysfs.plug_cp2112("1-3", Some("0003"), 10);
        let mut ports = Ports::new(sysfs.path());
        // The hub was connected after the start, and reports by port.
        sysfs.overcurrent("1-4", 1, 1);
        sysfs.overcurrent("1-4", 2, 1);
        let bridges = bridges(&sysfs);
        let found = ports.refresh(&bridges);
        assert_eq!(found.len(), 2);
        for (one, port) in found.iter().zip(["1-4.1", "1-4.2"]) {
            assert_eq!(one.port, port);
            assert_eq!(one.bridges, ["cp2112-0002", "mcp2221-0001"]);
        }
    }

    #[test]
    fn a_usb_3_port_shares_its_connector_with_a_usb_2_one() {
        let sysfs = Sysfs::new();
        sysfs.plug_mcp2221("1-2", Some("0001"), 8);
        sysfs.overcurrent("usb2", 2, 0);
        let port = "bus/usb/devices/2-0:1.0/usb2-port2/peer";
        let other = "../../1-0:1.0/usb1-port2";
        std::os::unix::fs::symlink(other, sysfs.path().join(port)).expect("it is new");
        let mut ports = Ports::new(sysfs.path());
        sysfs.overcurrent("usb2", 2, 1);
        let found = ports.refresh(&bridges(&sysfs));
        assert_eq!(found[0].port, "2-2");
        assert_eq!(found[0].bridges, ["mcp2221-0001"]);
    }

    #[test]
    fn a_hub_that_was_removed_says_nothing() {
        let sysfs = Sysfs::new();
        sysfs.overcurrent("1-4", 1, 3);
        let mut ports = Ports::new(sysfs.path());
        sysfs.remove_hub("1-4");
        assert_eq!(ports.refresh(&[]), []);
        // Another one in the same place starts from zero.
        sysfs.overcurrent("1-4", 1, 0);
        assert_eq!(ports.refresh(&[]), []);
        sysfs.overcurrent("1-4", 1, 1);
        assert_eq!(ports.refresh(&[])[0].events, 1);
    }
}
