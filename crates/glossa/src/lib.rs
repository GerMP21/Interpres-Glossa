// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The interface of Glossa. It never touches the hardware: everything goes through
//! the daemon.

pub mod adc;
pub mod ble;
pub mod bus_page;
pub mod can;
pub mod chart;
pub mod chips;
pub mod compose;
pub mod console;
pub mod current_loop;
pub mod daemon;
pub mod devices;
pub mod edges;
pub mod error_view;
pub mod gpio;
pub mod heard;
pub mod i2c;
pub mod infrared;
pub mod lease;
pub mod live_list;
pub mod log;
pub mod logic;
pub mod lora;
pub mod modbus;
pub mod modbus_tcp;
pub mod names;
pub mod network;
pub mod onewire;
pub mod port;
pub mod preferences;
pub mod protocols;
pub mod pwm;
pub mod radio;
pub mod registers;
pub mod remote;
pub mod report;
pub mod scripts;
pub mod sensors;
pub mod sessions;
pub mod settings;
pub mod spectrum;
pub mod spi;
pub mod terminal;
pub mod text;
pub mod uart;
pub mod wave;
pub mod widgets;
pub mod wifi;
pub mod window;

use gtk::{gdk, gio, glib};

pub const APP_ID: &str = "eco.interpres.Glossa";
/// License of the programs and the libraries.
pub const LICENSE: &str = env!("CARGO_PKG_LICENSE");

/// Loads the interface and the translations. GTK must be ready.
///
/// # Panics
///
/// Panics if the program was built wrong.
pub fn prepare() {
    text::prepare();
    gio::resources_register_include!("glossa.gresource").expect("the resources are valid");
    glib::set_application_name("Glossa");
    gtk::Window::set_default_icon_name(APP_ID);
    let style = gtk::CssProvider::new();
    style.load_from_resource("/eco/interpres/Glossa/style.css");
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &style,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}
