// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! Glossa, the graphical client for Interpres.

use std::{env, process::ExitCode};

use adw::prelude::*;
use glossa::{APP_ID, daemon::Daemon, window::Window};

const HELP: &str = "Usage: glossa [--renderer gl|vulkan|cairo]\n\n\
    Without --renderer, GTK chooses. Use cairo if the window is empty or has errors.";

fn main() -> ExitCode {
    let arguments: Vec<_> = env::args().skip(1).collect();
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        [] => {}
        ["--renderer", renderer @ ("gl" | "ngl" | "vulkan" | "cairo")] => {
            // GTK 4.24 gave `ngl` a new name.
            let renderer = if renderer == "ngl" { "gl" } else { renderer };
            // SAFETY: no other thread exists yet.
            unsafe { env::set_var("GSK_RENDERER", renderer) };
        }
        ["--help" | "-h"] => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        _ => {
            eprintln!("{HELP}");
            return ExitCode::from(2);
        }
    }
    let daemon = match Daemon::start(None) {
        Ok(daemon) => daemon,
        Err(error) => {
            eprintln!("glossa: {error}");
            return ExitCode::FAILURE;
        }
    };
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_startup(|_| glossa::prepare());
    app.connect_activate(move |app| {
        // A second start only shows the window that exists.
        if let Some(window) = app.active_window() {
            window.present();
            return;
        }
        let window = Window::new(&daemon);
        window.set_application(Some(app));
        window.present();
    });
    // The arguments were already read.
    if app.run_with_args::<&str>(&[]).get() == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
