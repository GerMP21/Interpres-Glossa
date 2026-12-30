// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Uses the real window in a compositor without a screen, against the daemon's
//! service with simulated bridges. Each case is a process, because GTK and the
//! language can only be prepared once.
//!
//! `SCREENSHOTS=directory` keeps a picture of what each case shows.

mod can;
mod devices;
mod gpio;
mod i2c;
mod infrared;
mod kernel;
mod log;
mod logic;
mod lora;
mod modbus;
mod modbus_tcp;
mod network;
mod onewire;
mod pwm;
mod radio;
mod remote;
mod scripts;
mod sensors;
mod sessions;
mod settings;
mod shell;
mod spectrum;
mod spi;
mod stage;
mod tour;
mod uart;

use std::{
    env,
    os::unix::process::CommandExt as _,
    path::Path,
    process::{Child, Command, ExitCode, Stdio},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    thread::{self, sleep},
    time::{Duration, Instant},
};

use interpres_testing::Process;
use rustix::process::{Pid, Signal, kill_process_group};

/// Name, language and what to do.
type Case = (&'static str, &'static str, fn());

const ENGLISH: &str = "en_US.UTF-8";
const SPANISH: &str = "es_UY.UTF-8";
const LIMIT: Duration = Duration::from_secs(100);

fn cases() -> Vec<Case> {
    let in_vm = env::var("INTERPRES_TEST_VM").is_ok_and(|value| value == "1");
    if in_vm {
        return kernel::CASES.to_vec();
    }
    [
        shell::CASES,
        devices::CASES,
        gpio::CASES,
        infrared::CASES,
        uart::CASES,
        can::CASES,
        modbus::CASES,
        modbus_tcp::CASES,
        scripts::CASES,
        sessions::CASES,
        settings::CASES,
        i2c::CASES,
        spi::CASES,
        logic::CASES,
        lora::CASES,
        sensors::CASES,
        spectrum::CASES,
        radio::CASES,
        network::CASES,
        onewire::CASES,
        pwm::CASES,
        remote::CASES,
        log::CASES,
        tour::CASES,
    ]
    .concat()
}

fn main() -> ExitCode {
    if let Ok(name) = env::var("GLOSSA_CASE") {
        let case = cases().into_iter().find(|case| case.0 == name);
        case.expect("the case exists").2();
        return ExitCode::SUCCESS;
    }
    // The arguments of Rust's own test programs that matter here.
    let filters: Vec<_> = env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .collect();
    let mut chosen = cases();
    chosen.retain(|case| filters.is_empty() || filters.iter().any(|f| case.0.contains(f)));
    if env::args().any(|argument| argument == "--list") {
        chosen.iter().for_each(|case| println!("{}: test", case.0));
        return ExitCode::SUCCESS;
    }
    println!("running {} tests", chosen.len());
    let directory = tempfile::tempdir().expect("a temporary directory");
    let _compositor = compositor(directory.path());
    let next = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    // They mostly wait, so a few at once finish much sooner.
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some((name, language, _)) = chosen.get(next.fetch_add(1, Relaxed)) {
                    let good = run(name, language, directory.path());
                    println!("test {name} ... {}", if good { "ok" } else { "FAILED" });
                    failed.fetch_add(usize::from(!good), Relaxed);
                }
            });
        }
    });
    let failed = failed.into_inner();
    let result = if failed == 0 { "ok" } else { "FAILED" };
    let passed = chosen.len() - failed;
    println!("test result: {result}. {passed} passed; {failed} failed; 0 ignored");
    ExitCode::from(u8::from(failed > 0))
}

fn compositor(directory: &Path) -> Process {
    // The GPU is only used if someone asks for it.
    let renderer = match env::var("GSK_RENDERER").as_deref() {
        Ok("gl" | "vulkan") => "--renderer=gl",
        _ => "--renderer=pixman",
    };
    let child = Command::new("weston")
        .args(["--backend=headless", renderer, "--socket=glossa"])
        .args([
            "--width=1280",
            "--height=900",
            "--idle-time=0",
            "--no-config",
        ])
        .env("XDG_RUNTIME_DIR", directory)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let compositor = Process(child.expect("weston is installed"));
    let start = Instant::now();
    while !directory.join("glossa").exists() {
        assert!(start.elapsed() < LIMIT, "weston did not start");
        sleep(Duration::from_millis(20));
    }
    compositor
}

fn run(name: &str, language: &str, directory: &Path) -> bool {
    let home = directory.join(name);
    std::fs::create_dir(&home).expect("it is new");
    let mut child = Command::new(env::current_exe().expect("it is running"))
        .env("GLOSSA_CASE", name)
        .env("XDG_RUNTIME_DIR", directory)
        .env("WAYLAND_DISPLAY", "glossa")
        .env("GDK_BACKEND", "wayland")
        .env(
            "GSK_RENDERER",
            env::var("GSK_RENDERER").unwrap_or("cairo".into()),
        )
        // Nothing of the user's session may change the result.
        .env("GSETTINGS_BACKEND", "memory")
        .env("ADW_DISABLE_PORTAL", "1")
        // It keeps the names without a screen reader.
        .env("GTK_A11Y", "test")
        .env(
            "ADW_DEBUG_HIGH_CONTRAST",
            if name.contains("contrast") { "1" } else { "0" },
        )
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .env_remove("DISPLAY")
        .env_remove("GTK_THEME")
        .env("HOME", &home)
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("LC_ALL", language)
        .env("LANGUAGE", "")
        // The pictures have local times.
        .env("TZ", "America/Montevideo")
        // What it starts has to end with it, even if it is stopped.
        .process_group(0)
        .spawn()
        .expect("it can run itself");
    wait(&mut child)
}

fn wait(child: &mut Child) -> bool {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("it is a child") {
            return status.success();
        }
        if start.elapsed() > LIMIT {
            println!("it did not end in {} s", LIMIT.as_secs());
            if let Some(group) = Pid::from_raw(child.id().cast_signed()) {
                let _ = kill_process_group(group, Signal::KILL);
            }
            let _ = child.wait();
            return false;
        }
        sleep(Duration::from_millis(10));
    }
}
