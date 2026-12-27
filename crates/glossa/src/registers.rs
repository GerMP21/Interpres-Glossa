// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What to read from a Modbus device, and how its values are shown. The serial line
//! and the network share it.

use std::{cell::RefCell, path::PathBuf, rc::Rc};

use adw::prelude::*;
use gtk::{gio, glib};
use interpres_decoders::modbus::{Data, Map, ReadFunction, ReadRequest, Value};

use crate::{
    live_list::Entry,
    log::{clock, now_ns},
    text::{fill, gettext},
    widgets::action_button,
};

const FUNCTIONS: [ReadFunction; 4] = [
    ReadFunction::HoldingRegisters,
    ReadFunction::InputRegisters,
    ReadFunction::Coils,
    ReadFunction::DiscreteInputs,
];

/// A row of the table: function and address.
pub type Place = (u8, u16);

/// A map, or a table with its addresses.
pub struct Registers {
    map: adw::ComboRow,
    maps: RefCell<Vec<PathBuf>>,
    table: adw::ComboRow,
    address: adw::EntryRow,
    count: adw::SpinRow,
}

impl Registers {
    #[must_use]
    pub fn new() -> Rc<Self> {
        let tables = FUNCTIONS.map(table_name);
        let tables = tables.each_ref().map(String::as_str);
        let registers = Rc::new(Self {
            map: adw::ComboRow::builder()
                .title(gettext("Registers"))
                .subtitle(gettext("A map gives them a name and a unit"))
                .build(),
            maps: RefCell::default(),
            table: adw::ComboRow::builder()
                .title(gettext("Table"))
                .model(&gtk::StringList::new(&tables))
                .build(),
            address: adw::EntryRow::builder()
                .title(gettext("First address, from 0"))
                .input_purpose(gtk::InputPurpose::Digits)
                .text("0")
                .build(),
            count: spin(&gettext("How many"), 1.0, 125.0),
        });
        registers.load_maps();
        let weak = Rc::downgrade(&registers);
        registers
            .map
            .connect_notify_local(Some("model"), move |_, _| {
                if let Some(registers) = weak.upgrade() {
                    registers.load_maps();
                }
            });
        registers
    }

    /// Adds the rows to a form.
    pub fn add_to(&self, form: &adw::PreferencesGroup) {
        form.add(&self.map);
        form.add(&self.table);
        form.add(&self.address);
        form.add(&self.count);
    }

    /// Calls `changed` each time that something else is chosen.
    pub fn when_changed(&self, changed: impl Fn() + Clone + 'static) {
        let own = changed.clone();
        self.map.connect_selected_notify(move |_| own());
        let own = changed.clone();
        self.table.connect_selected_notify(move |_| own());
        let own = changed.clone();
        self.address.connect_changed(move |_| own());
        self.count.connect_value_notify(move |_| changed());
    }

    /// Whether the user chose the addresses and not a map. It hides what is not used.
    pub fn by_hand(&self) -> bool {
        let by_hand = self.map.selected() == 0 || self.maps.borrow().is_empty();
        self.table.set_visible(by_hand);
        self.address.set_visible(by_hand);
        self.count.set_visible(by_hand);
        by_hand
    }

    /// The button that copies a map. What fails is written in `problem`.
    #[must_use]
    pub fn add_button(&self, problem: &gtk::Label) -> gtk::Button {
        let add = action_button("list-add-symbolic", &gettext("Add a map…"));
        let (map, problem) = (self.map.clone(), problem.clone());
        add.connect_clicked(move |_| {
            let (map, problem) = (map.clone(), problem.clone());
            glib::spawn_future_local(async move {
                match add_map(&map).await {
                    // It makes the list again.
                    Ok(true) => map.notify("model"),
                    Ok(false) => {}
                    Err(error) => problem.set_label(&error),
                }
            });
        });
        add
    }

    fn load_maps(&self) {
        let mut maps: Vec<_> = std::fs::read_dir(directory())
            .into_iter()
            .flatten()
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "toml")
            })
            .collect();
        maps.sort();
        let mut names = vec![gettext("Without a map")];
        names.extend(maps.iter().map(|path| {
            let name = path.file_stem().unwrap_or_default();
            crate::log::printable(&name.to_string_lossy())
        }));
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        // Changing the model calls this again, once.
        let known = self.maps.replace(maps);
        if known != *self.maps.borrow() || self.map.model().is_none() {
            self.map.set_model(Some(&gtk::StringList::new(&names)));
        }
    }

    /// The chosen map, or what is wrong with it.
    fn chosen_map(&self) -> Result<Option<Map>, String> {
        let maps = self.maps.borrow();
        let index = (self.map.selected() as usize).checked_sub(1);
        let Some(path) = index.and_then(|index| maps.get(index)) else {
            return Ok(None);
        };
        let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
        Map::parse(&text).map(Some)
    }

    fn function(&self) -> ReadFunction {
        FUNCTIONS[self.table.selected() as usize % FUNCTIONS.len()]
    }

    /// What to ask, or why it is not possible.
    ///
    /// # Errors
    ///
    /// Says what is wrong.
    pub fn requests(&self, device: u8) -> Result<(Option<Map>, Vec<ReadRequest>), String> {
        let map = self.chosen_map()?;
        if let Some(map) = map {
            let requests = map.requests(device)?;
            return Ok((Some(map), requests));
        }
        let address = self.address.text();
        let start = address
            .trim()
            .parse()
            .map_err(|_| gettext("The address is a number from 0 to 65535."))?;
        let count = u16::from(whole(self.count.value()));
        ReadRequest::new(device, self.function(), start, count).map(|request| (None, vec![request]))
    }
}

pub fn spin(title: &str, first: f64, last: f64) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(first, last, 1.0);
    row.set_title(title);
    row
}

pub fn table_name(function: ReadFunction) -> String {
    match function {
        ReadFunction::Coils => gettext("Coils"),
        ReadFunction::DiscreteInputs => gettext("Discrete inputs"),
        ReadFunction::HoldingRegisters => gettext("Holding registers"),
        ReadFunction::InputRegisters => gettext("Input registers"),
    }
}

/// The number that many manuals use, such as 40001 for the first holding register.
#[must_use]
pub fn manual_number(function: ReadFunction, address: u16) -> String {
    let table = match function {
        ReadFunction::Coils => 0,
        ReadFunction::DiscreteInputs => 1,
        ReadFunction::InputRegisters => 3,
        ReadFunction::HoldingRegisters => 4,
    };
    let number = u32::from(address) + 1;
    if number <= 9999 {
        format!("{table}{number:04}")
    } else {
        format!("{table}{number:05}")
    }
}

/// Where the maps of the user are.
fn directory() -> PathBuf {
    glib::user_data_dir().join("glossa/modbus")
}

/// A number of a form, whose limits are known.
pub fn whole(value: f64) -> u8 {
    u8::try_from(whole16(value)).unwrap_or(u8::MAX)
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it is limited first"
)]
pub fn whole16(value: f64) -> u16 {
    value.round().clamp(0.0, 65535.0) as u16
}

/// Copies a file of the user to the maps. Returns false if none was chosen.
async fn add_map(near: &adw::ComboRow) -> Result<bool, String> {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some(&gettext("Maps (TOML)")));
    filter.add_pattern("*.toml");
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder()
        .title(gettext("Choose a map"))
        .filters(&filters)
        .build();
    let window = near.root().and_downcast::<gtk::Window>();
    let file = match dialog.open_future(window.as_ref()).await {
        Ok(file) => file,
        Err(error) if error.matches(gtk::DialogError::Dismissed) => return Ok(false),
        Err(error) => return Err(error.to_string()),
    };
    let (Some(from), Some(name)) = (file.path(), file.basename()) else {
        return Err(gettext("The file cannot be read."));
    };
    let text = std::fs::read_to_string(from).map_err(|error| error.to_string())?;
    Map::parse(&text)?;
    std::fs::create_dir_all(directory()).map_err(|error| error.to_string())?;
    let mut to = directory().join(name);
    to.set_extension("toml");
    if to.exists() {
        return Err(gettext("There is already a map with this name."));
    }
    std::fs::write(to, text).map_err(|error| error.to_string())?;
    Ok(true)
}

/// `100 · 40101`: the number of the network and the one of many manuals.
fn numbers(function: ReadFunction, address: u16) -> String {
    format!("{address} · {}", manual_number(function, address))
}

pub fn describe_request(request: &ReadRequest) -> String {
    let (function, start) = (request.function(), request.start());
    let last = start.saturating_add(request.count().saturating_sub(1));
    fill(
        &gettext("{table}: from {first} to {last}. In manuals, from {from} to {to}."),
        &[
            ("table", &table_name(function)),
            ("first", &start.to_string()),
            ("last", &last.to_string()),
            ("from", &manual_number(function, start)),
            ("to", &manual_number(function, last)),
        ],
    )
}

fn on_off(on: bool) -> String {
    if on {
        gettext("on (1)")
    } else {
        gettext("off (0)")
    }
}

/// The original content of some addresses.
fn raw(data: &Data, at: usize, count: usize) -> String {
    match data {
        Data::Registers { values, .. } => values
            .iter()
            .skip(at)
            .take(count)
            .map(|value| format!("{value} (0x{value:04X})"))
            .collect::<Vec<_>>()
            .join(", "),
        Data::Bits { values, .. } => values
            .get(at)
            .map_or(String::new(), |on| u8::from(*on).to_string()),
        Data::Written { .. } | Data::Other => String::new(),
    }
}

/// One row for each value of an answer. Nothing gets an invented unit.
pub fn values(map: Option<&Map>, request: &ReadRequest, data: &Data) -> Vec<(Place, Entry)> {
    let function = request.function();
    let time = clock(now_ns());
    let time = time.split('.').next().unwrap_or_default();
    let place = |address| (function.code(), address);
    let details = |address: u16, count: u16| {
        let at = usize::from(address - request.start());
        fill(
            &gettext("{table} {numbers} · raw {raw} · read at {time}"),
            &[
                ("table", &table_name(function)),
                ("numbers", &numbers(function, address)),
                ("raw", &raw(data, at, count.into())),
                ("time", time),
            ],
        )
    };
    if let Some(map) = map {
        return map
            .values
            .iter()
            .filter_map(|definition| {
                let value = definition.value(request, data)?;
                let address = definition.register();
                let (value, dim) = match value {
                    Value::Bit(on) => (on_off(on), false),
                    Value::Number(number) => (
                        format!("{number} {}", definition.unit).trim_end().into(),
                        false,
                    ),
                    Value::NotANumber => (gettext("the device did not send a number"), true),
                };
                let entry = Entry {
                    title: crate::log::printable(&definition.name),
                    value: crate::log::printable(&value),
                    details: details(address, definition.registers()),
                    recent: false,
                    dim,
                };
                Some((place(address), entry))
            })
            .collect();
    }
    let entries: Vec<_> = match data {
        Data::Registers { values, .. } => values.iter().map(u16::to_string).collect(),
        Data::Bits { values, .. } => values.iter().map(|on| on_off(*on)).collect(),
        Data::Written { .. } | Data::Other => Vec::new(),
    };
    (request.start()..=u16::MAX)
        .zip(entries)
        .map(|(address, value)| {
            let entry = Entry {
                title: numbers(function, address),
                value,
                details: details(address, 1),
                ..Entry::default()
            };
            (place(address), entry)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ways_to_number_agree() {
        for (function, address, number) in [
            (ReadFunction::HoldingRegisters, 0, "40001"),
            (ReadFunction::HoldingRegisters, 9998, "49999"),
            (ReadFunction::HoldingRegisters, 9999, "410000"),
            (ReadFunction::HoldingRegisters, 65535, "465536"),
            (ReadFunction::InputRegisters, 7, "30008"),
            (ReadFunction::DiscreteInputs, 0, "10001"),
            (ReadFunction::Coils, 0, "00001"),
        ] {
            assert_eq!(manual_number(function, address), number);
        }
    }

    #[test]
    fn a_register_without_a_map_has_no_unit() {
        let request = ReadRequest::new(1, ReadFunction::HoldingRegisters, 100, 2).expect("valid");
        let data = Data::Registers {
            start: 100,
            values: vec![2300, 0xff9c],
        };
        let rows = values(None, &request, &data);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].1.title, "100 · 40101");
        assert_eq!(rows[0].1.value, "2300");
        assert!(rows[1].1.details.contains("raw 65436 (0xFF9C)"));
    }
}
