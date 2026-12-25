// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! I2C: which addresses answer, their registers and the values of known chips.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use gtk::{accessible::Property, glib};
use interpres_client::{
    ApiError, ErrorCode, I2cMessage, I2cReadRequest, I2cScan, I2cTransferRequest,
};
use interpres_common::{ChipValues, command, read_chip};
use interpres_decoders::profiles::{PROFILES, Profile};

use crate::{
    bus_page::BusPage,
    console::{Console, Described, Field, Kind, Operation, Value},
    log::hex,
    scripts,
    text::{self, fill, gettext},
    widgets::{
        action_button, announce_changes, ask, check_button, column, has_large_text, note, scrolled,
        when_pressed,
    },
};

const FIRST: u8 = 0x08;
const LAST: u8 = 0x77;
const ADDRESS: usize = 0;
/// What bridges and the daemon allow is checked there.
const LONGEST_READ: u32 = 8192;

/// What is known about an address.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Found {
    Present,
    Absent,
    Failed,
    NotScanned,
    Kernel,
}

impl Found {
    fn symbol(self) -> &'static str {
        match self {
            Self::Present => "●",
            Self::Absent => "–",
            Self::Failed => "!",
            Self::NotScanned => "?",
            Self::Kernel => "K",
        }
    }

    fn name(self) -> String {
        match self {
            Self::Present => gettext("present"),
            Self::Absent => gettext("no answer"),
            Self::Failed => gettext("error"),
            Self::NotScanned => gettext("not scanned"),
            Self::Kernel => gettext("in use by the kernel"),
        }
    }
}

/// What a scan says about an address.
#[must_use]
pub fn found(scan: Option<&I2cScan>, address: u8) -> Found {
    match scan {
        None => Found::NotScanned,
        Some(scan) if scan.present.contains(&address) => Found::Present,
        Some(scan) if scan.used_by_kernel.contains(&address) => Found::Kernel,
        Some(scan) if scan.failed.iter().any(|f| f.address == address) => Found::Failed,
        Some(scan) if scan.untested.contains(&address) => Found::NotScanned,
        Some(_) => Found::Absent,
    }
}

struct View {
    page: glib::WeakRef<BusPage>,
    map: gtk::FlowBox,
    cells: Vec<gtk::Button>,
    only_present: gtk::CheckButton,
    summary: gtk::Label,
    scan: RefCell<Option<I2cScan>>,
    values: adw::PreferencesGroup,
    rows: RefCell<Vec<adw::ExpanderRow>>,
    console: Rc<Console>,
    result: gtk::Label,
    /// What was done, as lines of a script.
    history: Rc<RefCell<Vec<String>>>,
    keep: gtk::Button,
    kept: gtk::Label,
}

/// Fills the page of a bus.
#[must_use]
pub fn view(page: &BusPage) -> gtk::Widget {
    let content = column();
    let scan = action_button("system-search-symbolic", &gettext("Scan the bus"));
    let about = gettext("It sends a short message to every address.");
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Addresses"))
        .description(&about)
        .build();
    content.append(&group);
    content.append(&scan);
    let summary = note("");
    let only_present = check_button(&gettext("Only the present ones"));
    let map = gtk::FlowBox::builder()
        .homogeneous(true)
        // Always a number that makes the columns easy to read.
        .min_children_per_line(if has_large_text() { 4 } else { 8 })
        .max_children_per_line(if has_large_text() { 4 } else { 16 })
        .selection_mode(gtk::SelectionMode::None)
        .row_spacing(2)
        .column_spacing(2)
        .css_classes(["addresses"])
        .build();
    for widget in [
        summary.upcast_ref::<gtk::Widget>(),
        only_present.upcast_ref(),
        map.upcast_ref(),
    ] {
        content.append(widget);
    }
    let cells: Vec<_> = (FIRST..=LAST)
        .map(|_| {
            let cell = gtk::Button::builder()
                .css_classes(["flat", "monospace", "address"])
                .build();
            map.append(&cell);
            cell
        })
        .collect();

    let values = adw::PreferencesGroup::builder()
        .title(gettext("Known chips"))
        .description(gettext(
            "Read the values of the chip at the address below, with units.",
        ))
        .build();
    let chips: Vec<_> = PROFILES
        .iter()
        .map(|profile| {
            let row = adw::ActionRow::builder().title(profile.title).build();
            let read = gtk::Button::builder()
                .label(gettext("Read values"))
                .valign(gtk::Align::Center)
                .build();
            row.add_suffix(&read);
            values.add(&row);
            (*profile, read)
        })
        .collect();

    let weak = page.downgrade();
    let result = note("");
    result.set_selectable(true);
    let shown = result.clone();
    let owner = weak.clone();
    let history = Rc::new(RefCell::new(Vec::new()));
    let keep = action_button("document-save-symbolic", &gettext("Save as a script…"));
    keep.set_visible(false);
    let kept = note("");
    let (done, offer) = (Rc::clone(&history), keep.clone());
    let described = weak.clone();
    let console = Console::new(
        fields(),
        operations(),
        Box::new(move |_, values| preview(described.upgrade().as_ref(), values)),
        Box::new(move |operation, values| {
            let (page, shown) = (owner.clone(), shown.clone());
            let (done, offer) = (Rc::clone(&done), offer.clone());
            glib::spawn_future_local(async move {
                let page = page.upgrade()?;
                shown.set_visible(false);
                let result = run(&page, operation, &values, &done).await;
                let past = match &result {
                    Ok(text) => text.clone().map(Ok),
                    Err(error) => {
                        let title = text::error(error.code).0;
                        // The daemon says some of them with the same words.
                        Some(Err(if error.message.starts_with(&title) {
                            error.message.clone()
                        } else {
                            format!("{title}. {}", error.message)
                        }))
                    }
                };
                if let Some(text) = page.report(result).flatten() {
                    offer.set_visible(true);
                    shown.set_label(&text);
                    shown.set_visible(true);
                }
                past
            })
        }),
    );
    let title = adw::PreferencesGroup::builder()
        .title(gettext("Registers"))
        .build();
    content.append(&values);
    content.append(&title);
    content.append(&console.root);
    result.add_css_class("monospace");
    content.append(&result);
    announce_changes(&result);
    content.append(&keep);
    content.append(&kept);
    content.append(&console.history);

    let view = Rc::new(View {
        page: weak,
        map,
        cells,
        only_present,
        summary,
        scan: RefCell::default(),
        values,
        rows: RefCell::default(),
        console,
        result,
        history,
        keep,
        kept,
    });
    view.connect(&scan, chips);
    show_limits(page);
    view.show_map();
    page.keep(view);
    scrolled(&content).upcast()
}

/// The bus clock and the limits, which nobody can change in the bridges of now.
fn show_limits(page: &BusPage) {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Bus"))
        .description(gettext("The bridge fixes them."))
        .build();
    page.add_settings(&group);
    let shown = RefCell::new(Vec::<adw::ActionRow>::new());
    let last = RefCell::new(Vec::new());
    page.lease().daemon().follow(page, move |page, state| {
        let Some(bridge) = state
            .equipment()
            .and_then(|equipment| equipment.bridge_of(page.lease().bus()))
        else {
            return;
        };
        let limits: Vec<_> = bridge
            .limits
            .iter()
            .filter(|limit| limit.name.starts_with("i2c"))
            .map(|limit| (limit.name.clone(), limit.value.clone()))
            .collect();
        if *last.borrow() == limits {
            return;
        }
        for row in shown.borrow_mut().drain(..) {
            group.remove(&row);
        }
        for (name, value) in &limits {
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(name)
                .subtitle(value)
                .css_classes(["property"])
                .build();
            group.add(&row);
            shown.borrow_mut().push(row);
        }
        let clock = limits.iter().find(|(name, _)| name == "i2c clock");
        page.summarize(clock.map_or("", |(_, value)| value));
        last.replace(limits);
    });
}

fn fields() -> Vec<Field> {
    let field = |label, kind, optional, initial| Field {
        label,
        kind,
        optional,
        initial,
    };
    vec![
        field(gettext("Address, hexadecimal"), Kind::Address, false, ""),
        field(
            gettext("Register, hexadecimal, optional"),
            Kind::Register,
            true,
            "",
        ),
        field(
            gettext("How many bytes, decimal"),
            Kind::Count(LONGEST_READ),
            false,
            "1",
        ),
        field(
            gettext("Bytes to write, hexadecimal"),
            Kind::Bytes,
            false,
            "",
        ),
    ]
}

fn operations() -> Vec<Operation> {
    vec![
        Operation {
            name: gettext("Read"),
            button: gettext("Read from the device"),
            writes: false,
            fields: vec![ADDRESS, 1, 2],
        },
        Operation {
            name: gettext("Write"),
            button: gettext("Write to the device"),
            writes: true,
            fields: vec![ADDRESS, 1, 3],
        },
    ]
}

fn address_of(values: &[Value]) -> u8 {
    match values.first() {
        Some(Value::Address(address)) => *address,
        _ => unreachable!("the form checks it"),
    }
}

fn register_of(values: &[Value]) -> (u16, u8) {
    match values.get(1) {
        Some(Value::Register { number, bytes }) => (*number, *bytes),
        _ => (0, 0),
    }
}

fn register_text((number, bytes): (u16, u8)) -> String {
    match bytes {
        0 => gettext("none"),
        1 => format!("{number:02X}"),
        _ => format!("{number:04X}"),
    }
}

/// The request that the form describes.
fn read_request(values: &[Value], length: u32) -> I2cReadRequest {
    let (register, register_bytes) = register_of(values);
    I2cReadRequest {
        address: address_of(values),
        register,
        register_bytes,
        length,
        clock_hz: 0,
    }
}

fn write_request(values: &[Value], data: &[u8]) -> I2cTransferRequest {
    let (register, register_bytes) = register_of(values);
    let mut message = register.to_be_bytes()[2 - usize::from(register_bytes)..].to_vec();
    message.extend(data);
    I2cTransferRequest {
        address: address_of(values),
        messages: vec![I2cMessage::write(message)],
        clock_hz: 0,
        memory_confirmed: false,
    }
}

fn preview(page: Option<&BusPage>, values: &[Value]) -> Described {
    let command = page.map(|page| {
        let (bus, voltage) = (page.lease().bus(), page.lease().voltage());
        match values.get(2) {
            Some(Value::Count(count)) => command::i2c_read(bus, &read_request(values, *count)),
            Some(Value::Bytes(bytes)) => {
                let voltage = voltage.map(|check| check.declared_mv);
                command::i2c_write(bus, &write_request(values, bytes), voltage)
            }
            _ => String::new(),
        }
    });
    Described {
        text: words(values),
        command: command.unwrap_or_default(),
    }
}

fn words(values: &[Value]) -> String {
    let address = format!("{:02X}", address_of(values));
    let register = register_text(register_of(values));
    match values.get(2) {
        Some(Value::Bytes(bytes)) => fill(
            &gettext("Address {address}, register {register}, write {bytes}"),
            &[
                ("address", &address),
                ("register", &register),
                ("bytes", &hex(bytes)),
            ],
        ),
        Some(Value::Count(count)) => fill(
            &gettext("Address {address}, register {register}, read bytes: {n}"),
            &[
                ("address", &address),
                ("register", &register),
                ("n", &count.to_string()),
            ],
        ),
        _ => String::new(),
    }
}

/// Does what the form says and returns what to show.
async fn run(
    page: &BusPage,
    operation: usize,
    values: &[Value],
    history: &RefCell<Vec<String>>,
) -> Result<Option<String>, ApiError> {
    match &values[2] {
        Value::Count(count) => read(page, values, *count, history).await,
        Value::Bytes(bytes) if operation == 1 => write(page, values, bytes, history).await,
        _ => unreachable!("the form has only these operations"),
    }
}

async fn read(
    page: &BusPage,
    values: &[Value],
    length: u32,
    history: &RefCell<Vec<String>>,
) -> Result<Option<String>, ApiError> {
    let request = read_request(values, length);
    let bus = page.lease().bus().to_owned();
    let lease = page.lease();
    lease.take().await?;
    let data = lease
        .daemon()
        .call(|client| async move { client.i2c_read(&bus, request).await })
        .await?;
    history.borrow_mut().push(command::i2c_read_line(&request));
    let text = gettext("Read from {address}, register {register}: {bytes}");
    Ok(Some(fill(
        &text,
        &[
            ("address", &format!("{:02X}", request.address)),
            ("register", &register_text(register_of(values))),
            ("bytes", &hex(&data.data)),
        ],
    )))
}

async fn write(
    page: &BusPage,
    values: &[Value],
    data: &[u8],
    history: &RefCell<Vec<String>>,
) -> Result<Option<String>, ApiError> {
    if !page.ensure_voltage().await? {
        return Ok(None);
    }
    let mut request = write_request(values, data);
    let mut done = send(page, request.clone()).await;
    // Nothing was sent, so this is a question and not a second attempt.
    if done
        .as_ref()
        .is_err_and(|e| e.code == ErrorCode::ConfirmationRequired)
    {
        let answer = ask(
            page,
            &gettext("Is it a memory?"),
            &gettext(
                "Memories usually have this address. Writing replaces part of the content, and \
                 Glossa cannot restore it. Copy the memory first if you may need it.",
            ),
            &gettext("Write anyway"),
        )
        .await;
        if !answer {
            return Ok(None);
        }
        request.memory_confirmed = true;
        done = send(page, request.clone()).await;
    }
    done?;
    let voltage = page.lease().voltage().map(|check| check.declared_mv);
    let voltage = voltage.unwrap_or_default();
    let declared = format!("voltage {}", f64::from(voltage) / 1000.0);
    let mut history = history.borrow_mut();
    // It is valid until another one.
    let last = history.iter().rfind(|line| line.starts_with("voltage"));
    if last != Some(&declared) {
        history.push(declared);
    }
    history.push(command::i2c_transfer_line(&request));
    let text = gettext(
        "Written to {address}, register {register}: {bytes}. The device accepted it; read it to \
         check.",
    );
    Ok(Some(fill(
        &text,
        &[
            ("address", &format!("{:02X}", request.address)),
            ("register", &register_text(register_of(values))),
            ("bytes", &hex(data)),
        ],
    )))
}

async fn send(page: &BusPage, request: I2cTransferRequest) -> Result<(), ApiError> {
    let bus = page.lease().bus().to_owned();
    page.lease()
        .daemon()
        .call(|client| async move { client.i2c_transfer(&bus, &request).await.map(|_| ()) })
        .await
}

impl View {
    fn connect(self: &Rc<Self>, scan: &gtk::Button, chips: Vec<(&'static Profile, gtk::Button)>) {
        when_pressed(scan, self, async |view| view.scan().await);
        when_pressed(&self.keep, self, async |view| {
            let Some(page) = view.page.upgrade() else {
                return;
            };
            let text = format!("bus i2c\n{}\n", view.history.borrow().join("\n"));
            let saved = scripts::save_new(&page, &text).await;
            if let Some(Some(name)) = page.report(saved) {
                let text = gettext("Saved in Scripts as {name}");
                view.kept.set_label(&fill(&text, &[("name", &name)]));
                view.kept.set_visible(true);
            }
        });
        for (profile, button) in chips {
            when_pressed(&button, self, async move |view| {
                view.read_chip(profile).await
            });
        }
        let view = Rc::downgrade(self);
        self.only_present.connect_toggled(move |_| {
            if let Some(view) = view.upgrade() {
                view.show_map();
            }
        });
        for (address, cell) in (FIRST..=LAST).zip(&self.cells) {
            let view = Rc::downgrade(self);
            cell.connect_clicked(move |_| {
                if let Some(view) = view.upgrade() {
                    view.console.fill(ADDRESS, &format!("{address:02X}"));
                    view.console
                        .root
                        .child_focus(gtk::DirectionType::TabForward);
                }
            });
        }
    }

    async fn scan(&self) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let done = async {
            let lease = page.lease();
            lease.take().await?;
            let bus = lease.bus().to_owned();
            lease
                .daemon()
                .call(|client| async move { client.i2c_scan(&bus).await })
                .await
        };
        // Without a result, what was known before is old.
        let scan = page.report(done.await);
        self.scan.replace(scan);
        self.show_map();
    }

    fn show_map(&self) {
        let scan = self.scan.borrow();
        let only_present = self.only_present.is_active();
        let mut present = 0;
        for (address, cell) in (FIRST..=LAST).zip(&self.cells) {
            let found = found(scan.as_ref(), address);
            present += usize::from(found == Found::Present);
            cell.set_label(&format!("{address:02X}\n{}", found.symbol()));
            let name = format!("{address:02X}: {}", found.name());
            cell.update_property(&[Property::Label(&name)]);
            cell.set_tooltip_text(Some(&name));
            if found == Found::Present {
                cell.add_css_class("present");
            } else {
                cell.remove_css_class("present");
            }
            let hidden = only_present && matches!(found, Found::Absent | Found::NotScanned);
            if let Some(child) = cell.parent() {
                child.set_visible(!hidden);
            }
        }
        self.map.set_visible(scan.is_some());
        self.only_present.set_visible(scan.is_some());
        let mut text = Vec::new();
        if let Some(scan) = &*scan {
            text.push(fill(
                &gettext("Present: {n}. Errors: {errors}. Not scanned: {missing}."),
                &[
                    ("n", &present.to_string()),
                    ("errors", &scan.failed.len().to_string()),
                    ("missing", &scan.untested.len().to_string()),
                ],
            ));
            text.push(gettext(
                "● present, – no answer, ! error, ? not scanned, K kernel",
            ));
            text.extend(scan.notes.iter().cloned());
        }
        self.summary.set_visible(!text.is_empty());
        self.summary.set_label(&text.join("\n"));
    }

    async fn read_chip(&self, profile: &'static Profile) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        for row in self.rows.borrow_mut().drain(..) {
            self.values.remove(&row);
        }
        self.result.set_visible(false);
        let Some(Value::Address(address)) = self.console.value(ADDRESS) else {
            let text = gettext("Choose the address of the chip first, in the map or below.");
            self.result.set_label(&text);
            self.result.set_visible(true);
            self.console
                .root
                .child_focus(gtk::DirectionType::TabForward);
            return;
        };
        if let Some(Some(values)) = page.report(chip(&page, address, profile).await) {
            self.show_values(&values);
        }
    }

    fn show_values(&self, values: &ChipValues) {
        for quantity in &values.quantities {
            let value = match quantity.value {
                Some(value) => format!("{value:.2} {}", quantity.unit),
                None => gettext("Not measured"),
            };
            let row = adw::ExpanderRow::builder()
                .use_markup(false)
                .title(format!("{}: {value}", quantity_name(quantity.name)))
                .build();
            if quantity.out_of_range() {
                row.set_subtitle(&gettext("Outside what the chip can measure"));
            }
            for (block, bytes) in values.profile.blocks.iter().zip(&values.blocks) {
                let source = adw::ActionRow::builder()
                    .use_markup(false)
                    .title(format!("{:02X}: {}", block.register, hex(bytes)))
                    .subtitle(block.name)
                    .build();
                row.add_row(&source);
            }
            self.values.add(&row);
            self.rows.borrow_mut().push(row);
        }
    }
}

/// Reads a chip, or nothing if the user did not want to wake it up.
async fn chip(
    page: &BusPage,
    address: u8,
    profile: &'static Profile,
) -> Result<Option<ChipValues>, ApiError> {
    let lease = page.lease();
    lease.take().await?;
    let try_reading = || {
        let bus = lease.bus().to_owned();
        lease.daemon().call(|client| async move {
            read_chip(&client, &bus, address, profile, |_| {
                std::future::ready(Ok(()))
            })
            .await
        })
    };
    match try_reading().await {
        Err(error) if error.code == ErrorCode::VoltageRequired => {
            // The chip is asleep and nothing was written yet.
            let answer = ask(
                page,
                &gettext("The chip is asleep"),
                &gettext(
                    "It needs one write to measure once. Its other settings become the usual ones \
                     of the chip.",
                ),
                &gettext("Write and measure"),
            )
            .await;
            if !answer || !page.ensure_voltage().await? {
                return Ok(None);
            }
            try_reading().await.map(Some)
        }
        other => other.map(Some),
    }
}

fn quantity_name(name: &str) -> String {
    match name {
        "Temperature" => gettext("Temperature"),
        "Pressure" => gettext("Pressure"),
        "Humidity" => gettext("Humidity"),
        _ => name.into(),
    }
}
