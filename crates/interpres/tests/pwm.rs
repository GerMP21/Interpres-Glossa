// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! PWM signals through the API, with a simulated bridge.

mod common;

use std::{sync::Arc, time::Duration};

use common::{client, serve_with_polkit};
use interpres::{
    pwm::Waveform,
    sim::{I2cBus, PwmChip},
};
use interpres_client::{Client, ErrorCode, PwmSignal};
use interpres_testing::{Answer, Bus, Polkit, Sysfs};
use rustix::io::Errno;
use tokio::sync::mpsc::Sender;

const BUS: &str = "pico-e660/pwm";
const PERIOD: u64 = 20_000_000;
const PULSE: u64 = 1_500_000;

struct Setup {
    bus: Bus,
    client: Client,
    polkit: Polkit,
    sysfs: Sysfs,
    _service: Sender<()>,
}

fn board(node: bool) -> Sysfs {
    let sysfs = Sysfs::new();
    sysfs.plug_pico("1-2", "0015", 0);
    let drivers = ["pico-i2c", "dln2-spi", "pico-gpio", "pico-adc"];
    sysfs.load_pico("1-2", drivers, 9);
    sysfs.pico_pwm("1-2", node);
    sysfs
}

async fn setup(chip: &PwmChip) -> Setup {
    let bus = Bus::start_for_current_user();
    let sysfs = board(true);
    let mut adapters = I2cBus::new().adapters();
    let chip = chip.clone();
    adapters.pwm = Arc::new(move |_| Box::new(chip.adapter()));
    let (service, polkit) = serve_with_polkit(&bus, &sysfs, "pico = true", adapters).await;
    let client = client(&bus).await;
    client.acquire(BUS).await.expect("it is free");
    Setup {
        bus,
        client,
        polkit,
        sysfs,
        _service: service,
    }
}

async fn ready(chip: &PwmChip) -> Setup {
    let setup = setup(chip).await;
    let voltage = setup.client.declare_voltage(BUS, 3300).await;
    voltage.expect("it is the one of the board");
    setup
}

impl Setup {
    fn file(&self, name: &str) -> String {
        let sessions = std::fs::read_dir(self.bus.directory().join("sessions")).expect("exists");
        sessions
            .map(|session| {
                let path = session.expect("it is readable").path().join(name);
                std::fs::read_to_string(path).unwrap_or_default()
            })
            .collect()
    }

    async fn error(&self, channel: u32, period: u64, pulse: u64) -> (ErrorCode, String) {
        let set = self.client.pwm_set(BUS, channel, period, pulse).await;
        let error = set.expect_err("it is not possible");
        (error.code, error.message)
    }
}

async fn until_off(chip: &PwmChip) {
    let off = async {
        while !chip.on().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let ended = tokio::time::timeout(Duration::from_secs(5), off).await;
    ended.expect("the signal stops");
}

#[tokio::test]
async fn a_signal_is_shown_recorded_and_then_made() {
    let chip = PwmChip::default();
    let setup = ready(&chip).await;
    let (period, pulse) = (PERIOD + 7, PULSE + 7);
    let seen = setup.client.pwm_round(BUS, 0, period, pulse).await;
    let seen = seen.expect("it is possible");
    let real = PwmSignal {
        channel: 0,
        period_ns: PERIOD,
        pulse_ns: PULSE,
    };
    assert_eq!(seen, real);
    assert!(chip.log().is_empty() && setup.polkit.confirmations().is_empty());

    let made = setup.client.pwm_set(BUS, 0, period, pulse).await;
    assert_eq!(made.expect("it is allowed"), real);
    assert_eq!(setup.polkit.confirmations().len(), 1);
    let writes = setup.file("escrituras.log");
    assert_eq!(writes.matches("pwm.set").count(), 1, "{writes}");
    let records = setup.file("transacciones.jsonl");
    let mut intents = records.lines().filter(|line| line.contains("\"pwm.set\""));
    let intent = intents.next().expect("it was recorded");
    for value in [period, pulse, PERIOD, PULSE] {
        assert!(intent.contains(&value.to_string()), "{intent}");
    }

    let channels = setup.client.pwm_describe(BUS).await.expect("it answers");
    let about: Vec<_> = channels.iter().map(|own| (&*own.pin, own.on)).collect();
    assert_eq!(about, [("GP2", true), ("GP3", false), ("GP10", false)]);
    assert_eq!(channels[1].shares_period_with, [0]);
    assert_eq!(
        (channels[0].period_ns, channels[0].pulse_ns),
        (PERIOD, PULSE)
    );

    setup.client.pwm_release(BUS, 0).await.expect("it stops");
    let made = format!("set 0 {PULSE}/{PERIOD}");
    // Never with a period of 0.
    assert_eq!(chip.log(), [made.as_str(), "release 0"]);
    assert!(setup.file("transacciones.jsonl").contains("pwm.release"));
}

#[tokio::test]
async fn nothing_starts_without_a_voltage_or_a_permission() {
    let chip = PwmChip::default();
    let setup = setup(&chip).await;
    let (code, _) = setup.error(0, PERIOD, PULSE).await;
    assert_eq!(code, ErrorCode::VoltageRequired);
    let voltage = setup.client.declare_voltage(BUS, 5000).await;
    voltage.expect_err("it is a board of 3.3 V");
    let voltage = setup.client.declare_voltage(BUS, 3300).await;
    voltage.expect("it is the one of the board");
    setup.polkit.answer(Answer::Decline);
    let (code, _) = setup.error(0, PERIOD, PULSE).await;
    assert_eq!(code, ErrorCode::PermissionDenied);

    // Without a place for the record, there is no signal either.
    setup.polkit.answer(Answer::Allow);
    let sessions = setup.bus.directory().join("sessions");
    std::fs::remove_dir_all(&sessions).expect("it is ours");
    std::fs::write(&sessions, "").expect("it is ours");
    let set = setup.client.pwm_set(BUS, 0, PERIOD, PULSE).await;
    set.expect_err("it cannot be recorded");
    assert!(chip.log().is_empty(), "{:?}", chip.log());
}

#[tokio::test]
async fn limits_and_other_channels_are_explained() {
    let chip = PwmChip::default();
    let setup = ready(&chip).await;
    for (channel, period, pulse, reason) in [
        (3, PERIOD, PULSE, "only 0, 1, 2"),
        (0, 167_114_251, PULSE, "from 20 ns to 167114250 ns"),
        (0, PULSE, PERIOD, "longer than its period"),
        (0, PERIOD, 0, "cannot be 0"),
        (0, PERIOD, 19, "shorter than what the bridge can make"),
    ] {
        let (code, message) = setup.error(channel, period, pulse).await;
        assert_eq!(code, ErrorCode::Unsupported);
        assert!(message.contains(reason), "{message}");
    }
    let client = &setup.client;
    let set = client.pwm_set(BUS, 0, PERIOD, PULSE).await;
    set.expect("it is possible");
    let (_, message) = setup.error(1, 1_000_000, 500_000).await;
    assert!(message.contains("with channel 0"), "{message}");
    let same = client.pwm_set(BUS, 1, PERIOD, 500_000).await;
    same.expect("it has the same period");
    let (_, message) = setup.error(0, 1_000_000, 500_000).await;
    assert!(message.contains("with channel 1"), "{message}");
    chip.take(2);
    let (code, message) = setup.error(2, PERIOD, PULSE).await;
    assert_eq!(code, ErrorCode::Busy);
    assert!(message.contains("GP10"), "{message}");
    // What was on did not change.
    let own = |pulse_ns| Waveform {
        period_ns: PERIOD,
        pulse_ns,
    };
    assert_eq!(chip.on(), [(0, own(PULSE)), (1, own(500_000))]);
}

#[tokio::test]
async fn a_doubtful_signal_is_never_left_on_nor_repeated() {
    let made = format!("set 0 {PULSE}/{PERIOD}");
    let expected = [made.as_str(), "release 0"];

    let chip = PwmChip::default();
    let setup = ready(&chip).await;
    chip.fail(Errno::IO, true);
    setup.error(0, PERIOD, PULSE).await;
    assert_eq!(chip.log(), expected);

    let chip = PwmChip::default();
    let setup = ready(&chip).await;
    chip.lie();
    let (_, message) = setup.error(0, PERIOD, PULSE).await;
    assert!(message.contains("and not what was shown"), "{message}");
    assert_eq!(chip.log(), expected);
}

#[tokio::test]
async fn a_signal_that_starts_too_late_is_stopped() {
    let chip = PwmChip::default();
    let setup = ready(&chip).await;
    chip.delay(interpres::pwm::LIMIT + Duration::from_millis(500));
    let (code, _) = setup.error(0, PERIOD, PULSE).await;
    assert_eq!(code, ErrorCode::Timeout);
    until_off(&chip).await;
    assert_eq!(
        chip.log()
            .iter()
            .filter(|own| own.starts_with("set"))
            .count(),
        1
    );
    let writes = setup.file("transacciones.jsonl");
    assert!(writes.contains("\"unknown\""), "{writes}");
}

#[tokio::test]
async fn signals_end_with_their_bus_and_their_client() {
    let chip = PwmChip::default();
    let setup = ready(&chip).await;
    let start = async |client: &Client| {
        for channel in [0, 2] {
            let set = client.pwm_set(BUS, channel, PERIOD, PULSE).await;
            set.expect("it is possible");
        }
    };
    start(&setup.client).await;
    setup.client.release(BUS).await.expect("both stop");
    assert!(chip.on().is_empty());

    // One that fails does not keep the other one, and closing the node ends it.
    let client = client(&setup.bus).await;
    client.acquire(BUS).await.expect("it is free");
    client
        .declare_voltage(BUS, 3300)
        .await
        .expect("it is right");
    start(&client).await;
    chip.fail_release(0);
    drop(client);
    until_off(&chip).await;
    let log = chip.log();
    assert!(
        log.ends_with(&["release 2".into(), "close 0".into()]),
        "{log:?}"
    );
}

#[tokio::test]
async fn without_a_node_it_is_not_offered_and_says_why() {
    let bus = Bus::start_for_current_user();
    let sysfs = board(false);
    let adapters = I2cBus::new().adapters();
    let (_service, _polkit) = serve_with_polkit(&bus, &sysfs, "pico = true", adapters).await;
    let client = client(&bus).await;
    let bridges = client.bridges().await.expect("it answers");
    let bridge = &bridges[0];
    assert!(bridge.buses.iter().any(|own| own.protocol == "gpio"));
    assert!(bridge.buses.iter().all(|own| own.protocol != "pwm"));
    let limit = bridge.limits.iter().find(|own| own.name == "pwm signals");
    let limit = limit.expect("the board has it");
    assert!(limit.value.contains("Linux 6.17"), "{limit:?}");
}

#[tokio::test]
async fn a_board_that_leaves_with_a_signal_is_recorded() {
    let chip = PwmChip::default();
    let setup = ready(&chip).await;
    let set = setup.client.pwm_set(BUS, 0, PERIOD, PULSE).await;
    set.expect("it is possible");
    setup.sysfs.unplug("1-2");
    setup._service.send(()).await.expect("it listens");
    until_off(&chip).await;
    // It stops the signal first, and then writes it.
    let written = async {
        while !setup
            .file("transacciones.jsonl")
            .contains("output_state_unknown")
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let written = tokio::time::timeout(Duration::from_secs(5), written).await;
    written.unwrap_or_else(|_| panic!("{}", setup.file("transacciones.jsonl")));
}
