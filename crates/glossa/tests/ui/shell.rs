// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The frame of the application: sizes, connection, errors and languages.

use adw::prelude::*;
use glossa::error_view::ErrorView;
use interpres_client::{ApiError, ErrorCode};

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, User, prepare},
};

pub const CASES: &[Case] = &[
    ("resize_keeps_what_is_open", ENGLISH, resize),
    ("daemon_stops_and_returns", ENGLISH, restart),
    ("another_version_is_refused", ENGLISH, version),
    ("every_error_is_explained", ENGLISH, errors),
    ("spanish_system", SPANISH, spanish),
];

fn resize() {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_mcp2221("1-2", None, 10);
    equipment.start_simple();
    let user = User::start(&equipment, 1200);
    user.expect("MCP2221");
    user.picture("shell-1200");
    user.press("I2C");
    user.expect("Voltage: Unknown");
    // Both sides are visible.
    assert!(user.sees("Choose by protocol"));
    user.picture("shell-bus-1200");
    user.resize(360);
    user.expect("Voltage: Unknown");
    assert!(!user.sees("Choose by protocol"));
    user.expect_usable();
    user.picture("shell-bus-360");
    // Back with the pointer, and the bus is still open.
    user.back();
    user.expect("Choose by protocol");
    user.picture("shell-360");
    user.press("I2C");
    user.expect("Voltage: Unknown");
}

fn restart() {
    let mut equipment = Equipment::new();
    let user = User::start(&equipment, 1200);
    user.expect("Interpres is not running");
    user.picture("shell-stopped");
    equipment.sysfs.plug_mcp2221("1-2", None, 10);
    equipment.start_simple();
    user.expect("MCP2221");
    user.expect_gone("Interpres is not running");
    user.press("I2C");
    equipment.stop();
    user.expect("There is no connection with Interpres. Trying again…");
    user.expect("Interpres is not running");
    // What was open stays open.
    assert!(user.sees("Voltage: Unknown"));
    equipment.sysfs.plug_cp2112("1-3", None, 11);
    equipment.start_simple();
    user.expect("CP2112");
    user.expect_gone("There is no connection with Interpres. Trying again…");
}

/// A daemon of the future.
struct Future;

#[zbus::interface(name = "eco.interpres.Daemon")]
impl Future {
    fn get_api_version(&self) -> (u16, u16) {
        (99, 0)
    }
}

fn version() {
    let equipment = Equipment::new();
    let address = equipment.bus.address().to_owned();
    let _service = equipment.run(async move {
        zbus::connection::Builder::address(address.as_str())
            .name("eco.interpres")
            .serve_at("/eco/interpres", Future)
            .build()
            .await
            .expect("it starts")
    });
    let user = User::start(&equipment, 360);
    user.expect("Glossa and Interpres have different versions");
    user.press("Technical details");
    user.expect("incompatible_version");
}

fn errors() {
    prepare();
    for code in ErrorCode::ALL {
        let window = gtk::Window::builder().default_width(360).build();
        let view = ErrorView::default();
        window.set_child(Some(&view));
        let mut error =
            ApiError::new(code, "What the daemon says", "What to do").on_bus("mcp2221-usb1-2/i2c");
        error.errno = Some(5);
        view.show_error(&error);
        let texts = labels(view.upcast_ref());
        let (title, action) = glossa::text::error(code);
        assert!(!title.is_empty() && !action.is_empty());
        assert!(
            texts.contains(&title) && texts.contains(&action),
            "{texts:?}"
        );
        assert!(texts.contains(&"Bus: mcp2221-usb1-2/i2c".to_owned()));
        let details = texts.iter().find(|text| text.starts_with(code.as_str()));
        let details = details.expect("the code is in the details");
        for part in ["What the daemon says", "What to do", "errno 5"] {
            assert!(details.contains(part), "{details}");
        }
    }
}

/// Every text, even inside something closed.
fn labels(widget: &gtk::Widget) -> Vec<String> {
    let mut found = Vec::new();
    if let Some(label) = widget.downcast_ref::<gtk::Label>() {
        found.push(label.text().into());
    }
    if let Some(expander) = widget.downcast_ref::<gtk::Expander>() {
        found.extend(expander.child().iter().flat_map(labels));
    }
    let mut child = widget.first_child();
    while let Some(widget) = child {
        found.extend(labels(&widget));
        child = widget.next_sibling();
    }
    found
}

fn spanish() {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_mcp2221("1-2", None, 10);
    equipment.start_simple();
    let user = User::start(&equipment, 360);
    user.expect("Elegir por protocolo");
    user.picture("shell-es-360");
    user.press("I2C");
    user.expect("Tensión: Desconocida");
    equipment.stop();
    user.back();
    user.expect("Interpres no está en marcha");
}
