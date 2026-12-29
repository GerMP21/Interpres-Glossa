// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Which bridges are connected, as units with stable identifiers.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs, io,
    path::PathBuf,
    sync::Arc,
};

use interpres_client::{Bridge, BridgeChange, Bus, ChangeKind, Limit};

use crate::{
    bridges::{self, Protocol},
    devices::{self, Node},
    gpio,
};

/// A connection of a USB device. The number changes every time it is plugged in,
/// even in the same port.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
struct Connection {
    usb: PathBuf,
    number: String,
}

/// Reads the label of a GPIO chip, which only its node says.
pub type Label = Arc<dyn Fn(&Node) -> io::Result<String> + Send + Sync>;

/// A connected bridge, with the nodes that can be used. There can be none.
struct Found {
    any: Node,
    nodes: Vec<Node>,
}

struct Entry {
    connection: Connection,
    bridge: Bridge,
    nodes: HashMap<String, Node>,
}

/// The connected bridges.
pub struct Registry {
    sysfs: PathBuf,
    entries: Vec<Entry>,
    /// Flags that are on, of the bridges that need one.
    experiments: Vec<&'static str>,
    /// Buses that stay although their device is not there.
    held: HashSet<String>,
    label: Label,
}

impl Registry {
    /// An empty registry. `sysfs` is `/sys` except in tests.
    #[must_use]
    pub fn new(sysfs: impl Into<PathBuf>) -> Self {
        Self {
            sysfs: sysfs.into(),
            entries: Vec::new(),
            experiments: Vec::new(),
            held: HashSet::new(),
            label: Arc::new(gpio::label),
        }
    }

    /// Reads the labels of the GPIO chips in another way.
    #[must_use]
    pub fn with_labels(self, label: Label) -> Self {
        Self { label, ..self }
    }

    /// Whether a GPIO chip has the lines of its bridge. The kernel can show others, and one
    /// that cannot be read yet is left for the next time.
    fn has_lines(&self, node: &Node) -> bool {
        node.protocol() != Protocol::Gpio
            || node
                .bridge()
                .gpio_label
                .is_none_or(|own| (self.label)(node).is_ok_and(|label| label == own))
    }

    /// Keeps the bridge of a bus, although its device leaves and another one takes its
    /// port. A logic analyzer does that when it receives its firmware.
    pub fn hold(&mut self, bus: &str) {
        self.held.insert(bus.into());
    }

    pub fn let_go(&mut self, bus: &str) {
        self.held.remove(bus);
    }

    /// Offers everything that a bridge behind a flag has.
    pub fn enable(&mut self, flag: &'static str) {
        self.experiments.push(flag);
    }

    /// The limits of a model, with the notice of the experimental ones first.
    fn limits(&self, found: &Found) -> Vec<Limit> {
        let Found { any, nodes } = found;
        let model = any.bridge();
        let enabled = self.is_enabled(model);
        let needs_module = |node: &Node| {
            // The analyzer of a board is one of its serial ports.
            !matches!(node.protocol(), Protocol::Uart | Protocol::Logic) || node.is_usb_analyzer()
        };
        let driven = nodes.iter().any(needs_module);
        let notice = model.experimental_limit(enabled, driven);
        let mut limits: Vec<_> = notice.into_iter().chain(model.limits()).collect();
        if let Some((end, control)) = model.rs485_firmware
            && any.product().is_some_and(|name| name.ends_with(end))
        {
            let mut limits = limits.iter_mut();
            if let Some(limit) = limits.find(|limit| limit.name == "rs485 direction") {
                limit.value = control.into();
            }
        }
        let has_signals = nodes.iter().any(|node| node.protocol() == Protocol::Pwm);
        if enabled && driven && !has_signals {
            for limit in limits
                .iter_mut()
                .filter(|own| own.name == bridges::PWM_LIMIT)
            {
                limit.value = bridges::PWM_MISSING.into();
            }
        }
        if let Err(problem) = model.check_firmware(any.firmware()) {
            for limit in limits.iter_mut().filter(|limit| limit.name == "firmware") {
                limit.value = format!("{problem}. Its buses cannot be used");
            }
        }
        limits
    }

    fn is_enabled(&self, model: &bridges::Bridge) -> bool {
        let flag = model.experimental_flag();
        flag.is_none_or(|flag| self.experiments.contains(&flag))
    }

    #[must_use]
    pub fn bridges(&self) -> Vec<Bridge> {
        let mut bridges: Vec<_> = self
            .entries
            .iter()
            .map(|entry| entry.bridge.clone())
            .collect();
        bridges.sort_by(|a, b| a.id.cmp(&b.id));
        bridges
    }

    /// Every bus with its protocol, in the order of the bridges.
    pub fn buses(&self) -> impl Iterator<Item = (&str, Protocol)> {
        let mut entries: Vec<_> = self.entries.iter().collect();
        entries.sort_by(|a, b| a.bridge.id.cmp(&b.bridge.id));
        entries.into_iter().flat_map(|entry| {
            entry.bridge.buses.iter().filter_map(|bus| {
                let node = entry.nodes.get(&bus.id)?;
                Some((bus.id.as_str(), node.protocol()))
            })
        })
    }

    /// The device behind a bus identifier.
    #[must_use]
    pub fn node(&self, bus: &str) -> Option<&Node> {
        self.entries.iter().find_map(|entry| entry.nodes.get(bus))
    }

    /// Looks at everything again and returns what changed since the last time.
    pub fn refresh(&mut self) -> Vec<BridgeChange> {
        let mut found: BTreeMap<Connection, Found> = BTreeMap::new();
        for node in devices::scan(&self.sysfs) {
            if node.protocol() == Protocol::Logic && !self.experiments.contains(&"logic_analyzer") {
                continue;
            }
            // Missing if it was disconnected during the scan.
            let Some(number) = attribute(&node, "devnum") else {
                continue;
            };
            let connection = Connection {
                usb: node.usb().into(),
                // The number of an analyzer changes with its firmware, and it is the
                // same device.
                number: if node.is_usb_analyzer() {
                    String::new()
                } else {
                    number
                },
            };
            let bridge = found.entry(connection).or_insert_with(|| Found {
                any: node.clone(),
                nodes: Vec::new(),
            });
            let model = node.bridge();
            let on = model.works_without_flag(node.protocol()) || self.is_enabled(model);
            if on && self.has_lines(&node) {
                bridge.nodes.push(node);
            }
        }

        let mut changes = Vec::new();
        self.entries.retain(|entry| {
            let held = |bus: &Bus| self.held.contains(&bus.id);
            let present =
                found.contains_key(&entry.connection) || entry.bridge.buses.iter().any(held);
            if !present {
                changes.push(BridgeChange {
                    kind: ChangeKind::Disconnected,
                    bridge: entry.bridge.clone(),
                });
            }
            present
        });

        let mut entries = std::mem::take(&mut self.entries);
        for entry in &mut entries {
            let Some(bridge) = found.remove(&entry.connection) else {
                continue;
            };
            let limits = self.limits(&bridge);
            let (buses, nodes) = buses(&entry.bridge.id, bridge.nodes);
            if buses != entry.bridge.buses {
                entry.bridge.buses = buses;
                entry.bridge.limits = limits;
                entry.nodes = nodes;
                changes.push(BridgeChange {
                    kind: ChangeKind::Changed,
                    bridge: entry.bridge.clone(),
                });
            }
        }

        self.entries = entries;

        let ids = self.new_ids(&found);
        for ((connection, bridge), id) in found.into_iter().zip(ids) {
            let limits = self.limits(&bridge);
            let Found { any, nodes } = bridge;
            let model = any.bridge();
            let port = port(&any);
            let serial = attribute(&any, "serial").unwrap_or_default();
            let usb_id = ["idVendor", "idProduct"]
                .map(|name| attribute(&any, name).unwrap_or_default())
                .join(":");
            let (buses, nodes) = buses(&id, nodes);
            let bridge = Bridge {
                id,
                model: model.name.into(),
                usb_id,
                serial,
                port,
                buses,
                limits,
            };
            changes.push(BridgeChange {
                kind: ChangeKind::Connected,
                bridge: bridge.clone(),
            });
            self.entries.push(Entry {
                connection,
                bridge,
                nodes,
            });
        }
        changes
    }

    /// Serial number if there is one, and the port if not. Some factories repeat
    /// serial numbers, so a repeated one is combined with the port.
    fn new_ids(&self, found: &BTreeMap<Connection, Found>) -> Vec<String> {
        let names: Vec<(String, String)> = found
            .values()
            .map(|Found { any, .. }| {
                let slug = any.bridge().slug;
                let port = format!("usb{}", port(any));
                // Only some of the identifiers of an analyzer have one.
                let is_logic = any.is_usb_analyzer();
                let serial = if is_logic {
                    None
                } else {
                    attribute(any, "serial")
                };
                let serial = simplify(&serial.unwrap_or_default());
                if serial.is_empty() {
                    (format!("{slug}-{port}"), format!("{slug}-{port}"))
                } else {
                    (
                        format!("{slug}-{serial}"),
                        format!("{slug}-{serial}-{port}"),
                    )
                }
            })
            .collect();
        names
            .iter()
            .map(|(short, long)| {
                let repeated = names.iter().filter(|(other, _)| other == short).count() > 1
                    || self.entries.iter().any(|entry| entry.bridge.id == *short);
                if repeated { long } else { short }.clone()
            })
            .collect()
    }
}

fn attribute(node: &Node, name: &str) -> Option<String> {
    let text = fs::read_to_string(node.usb().join(name)).ok()?;
    Some(text.trim().into())
}

/// USB port, such as `1-2.4`, which only depends on where it is plugged in.
fn port(node: &Node) -> String {
    let name = node.usb().file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// Keeps what is easy to type: lowercase letters, digits and dashes.
fn simplify(text: &str) -> String {
    let text: String = text
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    text.trim_matches('-').into()
}

fn buses(bridge: &str, mut nodes: Vec<Node>) -> (Vec<Bus>, HashMap<String, Node>) {
    // The names of the kernel change, and these do not.
    nodes.sort_by_cached_key(|node| (node.protocol(), channel(node), node.name().to_owned()));
    let mut used = HashSet::new();
    let mut buses = Vec::new();
    let mut by_id = HashMap::new();
    for node in nodes {
        let protocol = node.protocol().as_str();
        let mut id = format!("{bridge}/{protocol}{}", channel(&node));
        if !used.insert(id.clone()) {
            // Never seen, but two buses must not share an identifier.
            id = format!("{id}-{}", node.name());
        }
        buses.push(Bus {
            id: id.clone(),
            protocol: protocol.into(),
            node: node.name().into(),
        });
        by_id.insert(id, node);
    }
    (buses, by_id)
}

/// Number that tells apart several buses of the same kind in one bridge. It comes
/// from the hardware, so it does not depend on the order of appearance.
fn channel(node: &Node) -> String {
    match node.protocol() {
        Protocol::Uart => node.interface().unwrap_or_default().into(),
        Protocol::Can => fs::read_to_string(node.sysfs().join("dev_port"))
            .map_or_else(|_| "0".into(), |port| port.trim().into()),
        // The chip select, from a name such as `spidev0.1`. Most bridges have one.
        Protocol::Spi => match node.name().split_once('.') {
            Some((_, select)) if select != "0" => format!("-cs{select}"),
            _ => String::new(),
        },
        Protocol::I2c => {
            let name = node.adapter_name().unwrap_or_default();
            let mut known = node.bridge().i2c_buses.iter();
            known
                .find(|(start, _)| name.starts_with(start))
                .map_or_else(String::new, |(_, end)| (*end).into())
        }
        Protocol::Gpio
        | Protocol::Adc
        | Protocol::Logic
        | Protocol::Infrared
        | Protocol::Radio
        | Protocol::OneWire
        | Protocol::Pwm => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use interpres_testing::Sysfs;

    use super::*;

    fn summary(changes: &[BridgeChange]) -> Vec<(ChangeKind, &str, usize)> {
        changes
            .iter()
            .map(|change| {
                (
                    change.kind,
                    change.bridge.id.as_str(),
                    change.bridge.buses.len(),
                )
            })
            .collect()
    }

    #[test]
    fn a_bridge_is_one_unit_with_all_its_buses() {
        let sysfs = Sysfs::new();
        let mut registry = Registry::new(sysfs.path());
        assert_eq!(registry.refresh(), []);

        sysfs.plug_mcp2221("1-2", None, 8);
        let changes = registry.refresh();
        assert_eq!(
            summary(&changes),
            [(ChangeKind::Connected, "mcp2221-usb1-2", 4)]
        );
        let bridge = &changes[0].bridge;
        assert_eq!(bridge.usb_id, "04d8:00dd");
        let ids: Vec<_> = bridge.buses.iter().map(|bus| bus.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "mcp2221-usb1-2/i2c",
                "mcp2221-usb1-2/gpio",
                "mcp2221-usb1-2/adc",
                "mcp2221-usb1-2/uart0",
            ]
        );
        assert_eq!(
            registry.node(ids[0]).expect("the bus exists").name(),
            "i2c-8"
        );
        assert_eq!(registry.refresh(), [], "nothing changed");
    }

    #[test]
    fn a_bridge_with_old_firmware_is_listed_with_both_versions() {
        let sysfs = Sysfs::new();
        sysfs.plug_board("1-2", "0012", Some("simboard-i2c"), 7);
        sysfs.plug_board("1-3", "0014", None, 8);
        let mut registry = Registry::new(sysfs.path());
        registry.refresh();
        let bridges = registry.bridges();
        assert_eq!([bridges[0].buses.len(), bridges[1].buses.len()], [4, 3]);
        let value = |bridge: &Bridge, name: &str| {
            let limit = bridge.limits.iter().find(|limit| limit.name == name);
            limit.expect("it has that limit").value.clone()
        };
        let old = value(&bridges[0], "firmware");
        assert!(old.contains("0.12") && old.contains("0.14"), "{old}");
        assert_eq!(value(&bridges[1], "firmware"), "0.14 or newer");
        assert!(value(&bridges[1], "kernel driver").contains("simboard-i2c"));
    }

    #[test]
    fn the_order_of_appearance_does_not_matter() {
        let nodes = [
            ("class/i2c-dev", "1-2:1.2/hid/i2c-8/i2c-dev/i2c-8"),
            ("bus/gpio/devices", "1-2:1.2/hid/gpiochip1"),
            ("class/tty", "1-2:1.0/tty/ttyACM0"),
        ];
        let mut results = Vec::new();
        for order in [[0, 1, 2], [2, 1, 0], [1, 2, 0]] {
            let sysfs = Sysfs::new();
            let usb = sysfs.plug("1-2", "04d8", "00dd", Some("0001"));
            let mut registry = Registry::new(sysfs.path());
            let mut kinds = Vec::new();
            for index in order {
                let (list, path) = nodes[index];
                sysfs.node(list, &format!("{usb}/{path}"));
                kinds.extend(registry.refresh().into_iter().map(|change| change.kind));
            }
            use ChangeKind::{Changed, Connected};
            assert_eq!(kinds, [Connected, Changed, Changed]);
            results.push(registry.bridges());
        }
        assert_eq!(results[0], results[1]);
        assert_eq!(results[0], results[2]);
    }

    #[test]
    fn identical_bridges_are_told_apart() {
        let sysfs = Sysfs::new();
        let mut registry = Registry::new(sysfs.path());
        sysfs.plug_cp2112("1-3", None, 8);
        sysfs.plug_cp2112("1-4", None, 9);
        // A factory that repeats serial numbers.
        sysfs.plug_mcp2221("1-5", Some("0001"), 10);
        sysfs.plug_mcp2221("1-6", Some("0001"), 11);
        registry.refresh();
        let ids: Vec<_> = registry.bridges().into_iter().map(|b| b.id).collect();
        assert_eq!(
            ids,
            [
                "cp2112-usb1-3",
                "cp2112-usb1-4",
                "mcp2221-0001-usb1-5",
                "mcp2221-0001-usb1-6",
            ]
        );
    }

    #[test]
    fn an_identifier_never_changes_while_connected() {
        let sysfs = Sysfs::new();
        let mut registry = Registry::new(sysfs.path());
        sysfs.plug_mcp2221("1-5", Some("A 7"), 10);
        assert_eq!(registry.refresh()[0].bridge.id, "mcp2221-a-7");
        sysfs.plug_mcp2221("1-6", Some("A 7"), 11);
        let changes = registry.refresh();
        assert_eq!(
            summary(&changes),
            [(ChangeKind::Connected, "mcp2221-a-7-usb1-6", 4)]
        );
    }

    #[test]
    fn a_quick_replacement_in_the_same_port_is_noticed() {
        let sysfs = Sysfs::new();
        let mut registry = Registry::new(sysfs.path());
        sysfs.plug_mcp2221("1-2", Some("one"), 8);
        registry.refresh();
        sysfs.unplug("1-2");
        sysfs.plug_mcp2221("1-2", Some("one"), 8);
        let changes = registry.refresh();
        assert_eq!(
            summary(&changes),
            [
                (ChangeKind::Disconnected, "mcp2221-one", 4),
                (ChangeKind::Connected, "mcp2221-one", 4),
            ]
        );
    }

    #[test]
    fn an_experimental_bridge_says_what_is_missing() {
        let notice = |registry: &Registry| {
            let bridge = registry.bridges().remove(0);
            let buses: Vec<_> = bridge.buses.iter().map(|b| b.id.clone()).collect();
            assert_eq!(bridge.limits[0].name, "experimental");
            (buses, bridge.limits[0].value.clone())
        };
        const ALL: [&str; 5] = [
            "ch347-usb1-4/gpio",
            "ch347-usb1-4/i2c",
            "ch347-usb1-4/spi",
            "ch347-usb1-4/spi-cs1",
            "ch347-usb1-4/uart0",
        ];
        for (module, enabled, buses, text) in [
            (false, false, &ALL[4..], "ch347 = true"),
            (true, false, &ALL[4..], "ch347 = true"),
            (false, true, &ALL[4..], "module is not loaded"),
            (true, true, &ALL[..], "never tested"),
        ] {
            let sysfs = Sysfs::new();
            sysfs.plug_ch347("1-4", true, module.then_some(6));
            let mut registry = Registry::new(sysfs.path());
            if enabled {
                registry.enable("ch347");
            }
            registry.refresh();
            let (mut found, value) = notice(&registry);
            found.sort();
            assert_eq!(found, buses, "{module} {enabled}");
            assert!(value.contains(text), "{value}");
        }

        // The module arrives later, and it is still the same bridge.
        let sysfs = Sysfs::new();
        sysfs.plug_ch347("1-4", true, None);
        let mut registry = Registry::new(sysfs.path());
        registry.enable("ch347");
        registry.refresh();
        sysfs.load_ch347("1-4", true, 6);
        assert_eq!(
            summary(&registry.refresh()),
            [(ChangeKind::Changed, "ch347-usb1-4", 5)]
        );
        assert!(notice(&registry).1.contains("never tested"));
    }

    const MODULE: [&str; 4] = ["pico-i2c", "dln2-spi", "pico-gpio", "pico-adc"];

    /// A registry that reads the labels from the files of the fake sysfs.
    fn labelled(sysfs: &Sysfs, enabled: bool) -> Registry {
        let label = |node: &Node| fs::read_to_string(node.sysfs().join("label"));
        let mut registry = Registry::new(sysfs.path()).with_labels(Arc::new(label));
        if enabled {
            registry.enable("pico");
        }
        registry
    }

    /// The ends of the identifiers of the buses of the only bridge, and its limits.
    fn pico(registry: &Registry) -> (Vec<String>, Vec<Limit>) {
        let mut bridges = registry.bridges();
        assert_eq!(bridges.len(), 1);
        let bridge = bridges.remove(0);
        assert_eq!(bridge.id, "pico-e660");
        let end = |bus: &Bus| bus.id["pico-e660/".len()..].to_owned();
        (bridge.buses.iter().map(end).collect(), bridge.limits)
    }

    fn value<'a>(limits: &'a [Limit], name: &str) -> &'a str {
        let limit = limits.iter().find(|limit| limit.name == name);
        &limit.expect("it has that limit").value
    }

    const PORTS: [&str; 4] = ["uart1", "uart3", "uart5", "uart7"];

    #[test]
    fn a_pico_is_one_bridge_with_every_bus() {
        let sysfs = Sysfs::new();
        sysfs.plug_pico("1-2", "0015", 0);
        sysfs.load_pico("1-2", MODULE, 9);
        sysfs.pico_spi("1-2", 9, 1);
        sysfs.pico_spi("1-2", 9, 2);
        // The kernel can give the first number to the second bus.
        sysfs.pico_i2c("1-2", "pico-i2c2-1-2", 8);
        let mut registry = labelled(&sysfs, true);
        registry.refresh();
        let (buses, limits) = pico(&registry);
        let functions = ["i2c", "i2c2", "gpio", "adc"];
        let chips = ["spi", "spi-cs1", "spi-cs2"];
        assert_eq!(buses, [&functions[..], &PORTS, &chips].concat());
        let node = |bus: &str| registry.node(&format!("pico-e660/{bus}")).map(Node::name);
        assert_eq!([node("i2c"), node("i2c2")], [Some("i2c-9"), Some("i2c-8")]);
        assert_eq!(limits[0].name, "experimental");
        assert!(limits[0].value.contains("never tested"));
        assert!(value(&limits, "i2c second bus").contains("administrator"));
        assert!(value(&limits, "rs485 direction").starts_with("only with its firmware"));

        // The same names, although the numbers are the other way round.
        sysfs.unplug("1-2");
        sysfs.plug_pico("1-2", "0015", 0);
        sysfs.load_pico("1-2", MODULE, 7);
        sysfs.pico_i2c("1-2", "pico-i2c2-1-2", 8);
        registry.refresh();
        let node = |bus: &str| registry.node(&format!("pico-e660/{bus}")).map(Node::name);
        assert_eq!([node("i2c"), node("i2c2")], [Some("i2c-7"), Some("i2c-8")]);
    }

    #[test]
    fn a_pico_says_what_is_missing() {
        // Its flag is off, so not even its serial ports work.
        let sysfs = Sysfs::new();
        sysfs.plug_pico("1-2", "0015", 0);
        sysfs.load_pico("1-2", MODULE, 9);
        let mut registry = labelled(&sysfs, false);
        assert_eq!(registry.refresh().len(), 1);
        let (buses, limits) = pico(&registry);
        assert_eq!(buses, [""; 0]);
        assert!(limits[0].value.contains("pico = true"));
        assert_eq!(registry.refresh(), []);

        // With the drivers of Linux, and without the module.
        for drivers in [
            None,
            Some(["dln2-i2c", "dln2-other", "gpio-dln2", "dln2-adc"]),
        ] {
            let sysfs = Sysfs::new();
            sysfs.plug_pico("1-2", "0015", 0);
            if let Some(drivers) = drivers {
                sysfs.load_pico("1-2", drivers, 9);
            }
            let mut registry = labelled(&sysfs, true);
            registry.refresh();
            let (buses, limits) = pico(&registry);
            assert_eq!(buses, PORTS);
            assert!(limits[0].value.contains("module is not loaded"));
            assert!(value(&limits, "kernel driver").contains("pico-i2c"));
        }

        let sysfs = Sysfs::new();
        let usb = sysfs.plug_pico("1-2", "0014", 0);
        sysfs.write(&usb, "product", "Pico USB I/O Board RS-485");
        let mut registry = labelled(&sysfs, true);
        registry.refresh();
        let limits = pico(&registry).1;
        let firmware = value(&limits, "firmware");
        assert!(firmware.contains("0.14") && firmware.contains("0.15"));
        assert!(value(&limits, "rs485 direction").contains("GP2"));
    }

    #[test]
    fn only_the_chip_with_the_lines_is_gpio() {
        for lines_first in [true, false] {
            let sysfs = Sysfs::new();
            sysfs.plug_pico("1-2", "0015", 0);
            sysfs.load_pico("1-2", MODULE, 5);
            let other = if lines_first { 6 } else { 4 };
            sysfs.pico_gpio("1-2", "dln2-gpio.1.auto", other);
            let mut registry = labelled(&sysfs, true);
            registry.refresh();
            let gpio: Vec<_> = registry
                .buses()
                .filter(|(_, protocol)| *protocol == Protocol::Gpio)
                .map(|(bus, _)| bus.to_owned())
                .collect();
            assert_eq!(gpio, ["pico-e660/gpio"]);
            assert_eq!(registry.node(&gpio[0]).map(Node::name), Some("gpiochip5"));
        }

        // Its permissions arrive after it.
        let sysfs = Sysfs::new();
        let usb = sysfs.plug_pico("1-2", "0015", 0);
        sysfs.load_pico("1-2", MODULE, 5);
        let chip = format!("{usb}/1-2:1.0/dln2-gpio.1.auto/gpiochip5");
        fs::remove_file(sysfs.path().join(&chip).join("label")).expect("it existed");
        let mut registry = labelled(&sysfs, true);
        registry.refresh();
        assert!(!pico(&registry).0.contains(&"gpio".to_owned()));
        sysfs.label_gpio(&chip, "pico-gpio");
        assert_eq!(registry.refresh()[0].kind, ChangeKind::Changed);
        assert!(pico(&registry).0.contains(&"gpio".to_owned()));
    }

    #[test]
    fn a_mode_without_spi_explains_it() {
        let sysfs = Sysfs::new();
        sysfs.plug_ch347("1-4", false, Some(6));
        let mut registry = Registry::new(sysfs.path());
        registry.enable("ch347");
        registry.refresh();
        let bridge = registry.bridges().remove(0);
        assert!(bridge.buses.iter().all(|bus| bus.protocol != "spi"));
        assert_eq!(bridge.buses.len(), 3);
        let spi = bridge.limits.iter().find(|limit| limit.name == "spi");
        assert!(spi.expect("it is explained").value.contains("mode 1"));
    }

    #[test]
    fn several_channels_have_their_own_number() {
        let sysfs = Sysfs::new();
        let usb = sysfs.plug("1-2", "0403", "6010", Some("FT1"));
        for (interface, tty) in [(0, 1), (1, 0)] {
            sysfs.node(
                "class/tty",
                &format!("{usb}/1-2:1.{interface}/ttyUSB{tty}/tty/ttyUSB{tty}"),
            );
        }
        let mut registry = Registry::new(sysfs.path());
        registry.refresh();
        let node = |id| registry.node(id).expect("the bus exists").name();
        assert_eq!(node("ftdi-ft1/uart0"), "ttyUSB1");
        assert_eq!(node("ftdi-ft1/uart1"), "ttyUSB0");
    }
}
