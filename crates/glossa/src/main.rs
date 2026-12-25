// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Glossa, the graphical client for Interpres.

use std::{cell::Cell, env, process::ExitCode, rc::Rc};

use adw::prelude::*;
use glossa::{
    APP_ID,
    daemon::Daemon,
    preferences::{self, Preferences, Start},
    text::{fill, gettext},
    window::Window,
};
use gtk::glib;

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
    let explicit = env::var_os("GSK_RENDERER").is_some_and(|name| !name.is_empty());
    let marker = glib::user_cache_dir().join("glossa/starting");
    let start = preferences::start(&Preferences::default(), &marker, explicit);
    if let Start::Use(renderer, _) = start {
        // SAFETY: no other thread exists yet.
        unsafe { env::set_var("GSK_RENDERER", renderer) };
    }
    let start = Rc::new(start);
    let daemon = match Daemon::start(None) {
        Ok(daemon) => daemon,
        Err(error) => {
            eprintln!("glossa: {error}");
            return ExitCode::FAILURE;
        }
    };
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_startup(|_| glossa::prepare());
    let used = Rc::clone(&start);
    app.connect_activate(move |app| {
        // A second start only shows the window that exists.
        if let Some(window) = app.active_window() {
            window.present();
            return;
        }
        let window = Window::new(&daemon);
        window.set_application(Some(app));
        let start = Rc::clone(&start);
        window.connect_map(move |window| watch_first_frame(window, &start));
        window.present();
    });
    // The arguments were already read.
    let code = app.run_with_args::<&str>(&[]).get();
    // It was closed before the first frame, which is not a failure to draw.
    if let Start::Use(_, trial) = &*used {
        trial.succeeded();
    }
    if code == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Once something was drawn, the renderer works. If the one of the preferences was
/// not used, it says why.
fn watch_first_frame(window: &Window, start: &Rc<Start>) {
    if let Start::Rejected(renderer) = &**start {
        window.explain(
            &gettext("Glossa changed how it draws"),
            &fill(
                &gettext(
                    "The last start with \u{201c}{renderer}\u{201d} did not finish, or it does \
                     not exist. Glossa uses the automatic choice now. You can choose another in \
                     Settings.",
                ),
                &[("renderer", renderer)],
            ),
        );
    }
    let Some(clock) = window.frame_clock() else {
        return;
    };
    let (start, done) = (Rc::clone(start), Cell::new(false));
    clock.connect_after_paint(move |_| {
        if let Start::Use(_, trial) = &*start
            && !done.replace(true)
        {
            trial.succeeded();
        }
    });
}
