// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! GPIO and ADC through the API, with simulated chips.

mod common;

use std::time::Duration;

use common::{client, serve_with_polkit};
use interpres::sim::{AdcInput, GpioChip, I2cBus, adapters};
use interpres_client::{Client, ErrorCode, GpioDirection, GpioEdge};
use interpres_testing::{Answer, Bus, Polkit, Sysfs};
use tokio::sync::mpsc::Sender;

const GPIO: &str = "mcp2221-usb1-2/gpio";
const ADC: &str = "mcp2221-usb1-2/adc";

struct Setup {
    bus: Bus,
    chip: GpioChip,
    adc: AdcInput,
    polkit: Polkit,
    _sysfs: Sysfs,
    _service: Sender<()>,
}

async fn setup() -> Setup {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", None, 8);
    sysfs.plug_cp2112("1-3", None, 9);
    let (chip, adc) = (GpioChip::new(4), AdcInput::default());
    let adapters = adapters(&I2cBus::new(), &chip, &adc);
    let (service, polkit) = serve_with_polkit(&bus, &sysfs, "", adapters).await;
    Setup {
        bus,
        chip,
        adc,
        polkit,
        _sysfs: sysfs,
        _service: service,
    }
}

impl Setup {
    async fn ready(&self) -> Client {
        let client = client(&self.bus).await;
        client.acquire(GPIO).await.expect("it is free");
        client.declare_voltage(GPIO, 3300).await.expect("valid");
        client
    }

    fn records(&self) -> String {
        let sessions = std::fs::read_dir(self.bus.directory().join("sessions")).expect("exists");
        sessions
            .map(|session| {
                let path = session.expect("it is readable").path();
                std::fs::read_to_string(path.join("transacciones.jsonl")).expect("it exists")
            })
            .collect()
    }

    async fn wait_until_released(&self) {
        tokio::time::timeout(Duration::from_secs(10), async {
            while !self.chip.outputs().is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the outputs return to input in time");
    }
}

#[tokio::test]
async fn an_output_needs_permission_and_lasts_as_long_as_its_client() {
    let setup = setup().await;
    let first = setup.ready().await;
    first.gpio_set(GPIO, 0, true).await.expect("it is allowed");
    first.gpio_set(GPIO, 1, true).await.expect("it is allowed");
    assert_eq!(setup.chip.outputs(), [0, 1]);
    assert!(first.gpio_get(GPIO, 0).await.expect("it reads"));
    assert_eq!(setup.polkit.confirmations().len(), 1);

    first.release(GPIO).await.expect("it is its own");
    assert!(setup.chip.outputs().is_empty());
    assert!(setup.records().contains(r#""inputs":[0,1]"#));

    setup.polkit.answer(Answer::Decline);
    let second = setup.ready().await;
    let error = second.gpio_set(GPIO, 0, true).await.expect_err("declined");
    assert_eq!(error.code, ErrorCode::PermissionDenied);
    assert!(setup.chip.outputs().is_empty());
}

#[tokio::test]
async fn an_output_returns_to_input_when_its_client_dies() {
    let setup = setup().await;
    let connection = setup.bus.connect().await;
    let doomed = Client::with_connection(&connection)
        .await
        .expect("it answers");
    doomed.acquire(GPIO).await.expect("it is free");
    doomed.declare_voltage(GPIO, 3300).await.expect("valid");
    doomed.gpio_set(GPIO, 2, true).await.expect("it is allowed");
    assert_eq!(setup.chip.outputs(), [2]);
    drop(doomed);
    connection.close().await.expect("it closes");
    setup.wait_until_released().await;
}

#[tokio::test]
async fn a_failure_to_release_is_reported() {
    let setup = setup().await;
    let client = setup.ready().await;
    client.gpio_set(GPIO, 0, true).await.expect("it is allowed");
    setup.chip.fail_release(0);
    let error = client.release(GPIO).await.expect_err("it fails");
    assert_eq!(error.code, ErrorCode::BusFailure);
    assert!(setup.records().contains(r#""operation":"gpio.release""#));
}

#[tokio::test]
async fn pins_with_other_functions_and_edges_are_refused() {
    let setup = setup().await;
    setup.chip.set_other_function(1);
    let client = setup.ready().await;
    let lines = client.gpio_lines(GPIO).await.expect("it works");
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0].direction, GpioDirection::Input);
    let error = client.gpio_get(GPIO, 1).await.expect_err("it is not GPIO");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(error.message.contains("another function"), "{error}");
    assert_eq!(error.errno, Some(2));

    client.acquire("cp2112-usb1-3/gpio").await.expect("free");
    for (bus, reason) in [(GPIO, "no interrupts"), ("cp2112-usb1-3/gpio", "every few")] {
        let error = client.gpio_watch_edges(bus, &[0], GpioEdge::Both).await;
        let error = error.err().expect("no edges");
        assert_eq!(error.code, ErrorCode::Unsupported);
        assert!(error.message.contains(reason), "{error}");
        assert!(error.action.contains("periodically"));
    }
}

#[tokio::test]
async fn volts_need_a_known_reference() {
    let setup = setup().await;
    let client = client(&setup.bus).await;
    client.acquire(ADC).await.expect("it is free");
    setup.adc.set(0, 500, Some(4.0));
    let reading = client.adc_read(ADC, 0, None).await.expect("it reads");
    assert!((reading.millivolts - 2000.0).abs() < 1e-9);
    setup.adc.set(0, 500, Some(1.0));
    let reading = client.adc_read(ADC, 0, None).await.expect("it reads");
    assert!(!reading.scale_known);
    let reading = client.adc_read(ADC, 0, Some(5000)).await;
    assert!(reading.expect("it reads").scale_known);

    let error = client.adc_read(ADC, 0, Some(12_000)).await;
    assert_eq!(error.expect_err("too high").code, ErrorCode::Unsupported);
    let error = client.adc_read(ADC, 2, None).await.expect_err("missing");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(
        error.message.contains("not configured as analog"),
        "{error}"
    );
}

/// The simulated board, with its limits of 3.3 V, 12 bits with sign and a line for SPI.
async fn board(firmware: &str) -> (Setup, Client) {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_board("1-2", firmware, Some("simboard-i2c"), 8);
    let (chip, adc) = (GpioChip::new(4), AdcInput::default());
    let adapters = adapters(&I2cBus::new(), &chip, &adc);
    let (service, polkit) = serve_with_polkit(&bus, &sysfs, "", adapters).await;
    let client = client(&bus).await;
    let setup = Setup {
        bus,
        chip,
        adc,
        polkit,
        _sysfs: sysfs,
        _service: service,
    };
    (setup, client)
}

#[tokio::test]
async fn a_voltage_that_the_bridge_does_not_support_is_refused() {
    let (setup, client) = board("0014").await;
    let gpio = "simboard-usb1-2/gpio";
    client.acquire(gpio).await.expect("it is free");
    client.declare_voltage(gpio, 3300).await.expect("supported");
    let error = client.declare_voltage(gpio, 5000).await;
    let error = error.expect_err("it would destroy it");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(error.message.contains("only 3.3 V"), "{error}");
    // The circuit has 5 V, so what was declared before is not true either.
    let error = client.gpio_set(gpio, 0, true).await.expect_err("unknown");
    assert_eq!(error.code, ErrorCode::VoltageRequired);
    assert!(setup.chip.outputs().is_empty() && setup.polkit.confirmations().is_empty());
}

#[tokio::test]
async fn a_line_that_the_bridge_needs_is_refused() {
    let (setup, client) = board("0014").await;
    let gpio = "simboard-usb1-2/gpio";
    client.acquire(gpio).await.expect("it is free");
    client.declare_voltage(gpio, 3300).await.expect("supported");
    let lines = client.gpio_lines(gpio).await.expect("it works");
    let users: Vec<_> = lines.iter().map(|line| line.used_by.as_str()).collect();
    assert_eq!(users, ["", "the SPI bus of the bridge", "", ""]);
    let read = client.gpio_get(gpio, 1).await.map(|_| ());
    let write = client.gpio_set(gpio, 1, true).await;
    let edges = client
        .gpio_watch_edges(gpio, &[1], GpioEdge::Both)
        .await
        .map(|_| ());
    for refused in [read, write, edges] {
        let error = refused.expect_err("it is not free");
        assert_eq!(error.code, ErrorCode::Unsupported);
        assert!(error.message.contains("SPI bus"), "{error}");
    }
    assert!(setup.chip.outputs().is_empty() && setup.polkit.confirmations().is_empty());
    let records = setup.records();
    assert!(!records.contains("gpio.get") && !records.contains("gpio.set"));
    client.gpio_set(gpio, 0, true).await.expect("it is free");
}

#[tokio::test]
async fn a_bridge_with_old_firmware_is_not_opened() {
    let (_setup, client) = board("0012").await;
    for bus in ["i2c", "gpio", "adc", "uart0"] {
        let error = client.acquire(&format!("simboard-usb1-2/{bus}")).await;
        let error = error.expect_err("it is old");
        assert_eq!(error.code, ErrorCode::Unsupported);
        assert!(error.message.contains("0.14") && error.message.contains("0.12"));
        assert!(error.action.contains("firmware"), "{error}");
    }
}

#[tokio::test]
async fn the_converter_of_another_bridge_uses_its_own_facts() {
    let (setup, client) = board("0014").await;
    let adc = "simboard-usb1-2/adc";
    client.acquire(adc).await.expect("it is free");
    for (channel, raw) in [(0, 2048), (1, -100), (3, 1024)] {
        setup.adc.set(channel, raw, Some(0.5));
    }
    assert_eq!(client.adc_channels(adc).await.expect("it lists"), [0, 1, 3]);
    let reading = client.adc_read(adc, 1, None).await.expect("it reads");
    assert_eq!((reading.min_raw, reading.max_raw), (-2048, 2047));
    assert!((reading.millivolts + 50.0).abs() < 1e-9);
    let reading = client.adc_read(adc, 3, Some(3300)).await;
    assert!((reading.expect("it reads").millivolts - 1650.0).abs() < 1e-9);
    let error = client.adc_read(adc, 0, None).await.expect_err("impossible");
    assert!(error.message.contains("2048"), "{error}");
    let error = client.adc_read(adc, 3, Some(5000)).await;
    assert!(error.expect_err("fixed").message.contains("3.3 V"));
}

#[tokio::test]
async fn a_loop_is_declared_and_nothing_is_read() {
    let setup = setup().await;
    let client = client(&setup.bus).await;
    client.acquire(ADC).await.expect("it is free");
    let good = [("resistor_ohm", "100"), ("name", "Presión del tanque")];
    client
        .adc_declare_loop(ADC, 0, &good, false)
        .await
        .expect("it is recorded");
    let long = "a".repeat(65);
    for wrong in [
        &[][..],
        &[("Resistor", "100")],
        &[("name", "a\nb")],
        &[("name", "")],
        &[("name", &long)],
    ] {
        let done = client.adc_declare_loop(ADC, 0, wrong, false).await;
        assert_eq!(
            done.expect_err("it is not valid").code,
            ErrorCode::Unsupported
        );
    }
    let records = setup.records();
    assert_eq!(records.lines().count(), 1, "{records}");
    let expected = r#""operation":"loop.declare""#;
    assert!(records.contains(expected) && records.contains("Presión del tanque"));
}
