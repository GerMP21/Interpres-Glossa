// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A Raspberry Pi Pico with the firmware Pico USB I/O Board, with simulated buses.

mod common;

use std::sync::Arc;

use common::{client, serve};
use interpres::{
    hardware::Adapters,
    sim::{AdcInput, GpioChip, I2cBus, SerialLine, SpiBus, adapters},
};
use interpres_client::{
    Client, ErrorCode, I2cReadRequest, ReceptionErrors, SpiTransferRequest, UartParity,
    UartSettings,
};
use interpres_testing::{Bus, Sysfs};
use rustix::io::Errno;
use tokio::sync::mpsc::Sender;

const MODULE: [&str; 4] = ["pico-i2c", "dln2-spi", "pico-gpio", "pico-adc"];

struct Setup {
    bus: Bus,
    sysfs: Sysfs,
    i2c: I2cBus,
    spi: SpiBus,
    chip: GpioChip,
    service: Sender<()>,
}

fn plug(sysfs: &Sysfs) {
    sysfs.plug_pico("1-2", "0015", 0);
    sysfs.load_pico("1-2", MODULE, 9);
    sysfs.pico_spi("1-2", 9, 1);
}

async fn setup() -> Setup {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    plug(&sysfs);
    let (i2c, spi, chip) = (I2cBus::new(), SpiBus::joined(), GpioChip::new(29));
    let input = AdcInput::default();
    for channel in 0..4 {
        input.set(channel, 2048, Some(0.805_664_062));
    }
    let (chips, line) = (spi.clone(), SerialLine::new());
    line.set_errors(ReceptionErrors::default());
    let adapters = Adapters {
        spi: Arc::new(move |_| chips.adapter()),
        uart: Arc::new(move |_| line.adapter()),
        ..adapters(&i2c, &chip, &input)
    };
    let service = serve(&bus, &sysfs, "pico = true", adapters).await;
    Setup {
        bus,
        sysfs,
        i2c,
        spi,
        chip,
        service,
    }
}

async fn ready(client: &Client, bus: &str) {
    client.acquire(bus).await.expect("it is free");
    client.declare_voltage(bus, 3300).await.expect("valid");
}

#[tokio::test]
async fn its_pins_and_channels_are_only_the_ones_of_the_circuit() {
    let setup = setup().await;
    let client = client(&setup.bus).await;
    let gpio = "pico-e660/gpio";
    ready(&client, gpio).await;
    for (line, keeper) in [(4, "I2C"), (18, "SPI"), (8, "serial"), (23, "Pico")] {
        let error = client.gpio_set(gpio, line, true).await;
        let error = error.expect_err("it belongs to another bus");
        assert_eq!(error.code, ErrorCode::Unsupported);
        assert!(error.message.contains(keeper), "{error}");
        assert!(client.gpio_get(gpio, line).await.is_err());
    }
    assert_eq!(setup.chip.outputs(), [0_usize; 0]);
    client.gpio_set(gpio, 7, true).await.expect("it is free");
    assert_eq!(setup.chip.outputs(), [7]);
    let error = client.declare_voltage(gpio, 5000).await;
    assert!(error.expect_err("5 V").message.contains("only 3.3 V"));

    let adc = "pico-e660/adc";
    client.acquire(adc).await.expect("it is free");
    assert_eq!(client.adc_channels(adc).await.expect("it lists"), [0, 1, 2]);
    let reading = client.adc_read(adc, 1, None).await.expect("it reads");
    assert!((reading.millivolts - 1650.0).abs() < 0.01, "{reading:?}");
    assert_eq!(reading.max_raw, 4095);
    assert!(reading.reference.starts_with("3.3 V"), "{reading:?}");
    assert_eq!(reading.notes, ["Channel 1 is GP27."]);
    let error = client.adc_read(adc, 3, None).await;
    let error = error.expect_err("it measures the supply of the board");
    assert!(error.message.contains("does not measure the circuit"));
}

#[tokio::test]
async fn an_unfinished_spi_transfer_ends_the_use_of_spi() {
    let setup = setup().await;
    let client = client(&setup.bus).await;
    let (first, second) = ("pico-e660/spi", "pico-e660/spi-cs1");
    ready(&client, first).await;
    ready(&client, second).await;
    let request = SpiTransferRequest {
        data: vec![1, 2, 3],
        ..SpiTransferRequest::default()
    };
    client.spi_transfer(first, &request).await.expect("works");
    setup.spi.fail_with(Some(Errno::TIMEDOUT));
    let error = client.spi_transfer(first, &request).await;
    let error = error.expect_err("the board did not answer");
    assert_eq!(error.code, ErrorCode::Timeout);
    assert!(error.message.contains("unknown"));

    // The board could answer now, and it would look like another answer.
    setup.spi.fail_with(None);
    let sent = setup.spi.log().len();
    for bus in [first, second] {
        let error = client.spi_transfer(bus, &request).await;
        let error = error.expect_err("the late answer can arrive");
        assert_eq!(error.code, ErrorCode::Degraded);
        assert!(error.message.contains("nothing was sent"), "{error}");
    }
    client.release(first).await.expect("it is ours");
    ready(&client, first).await;
    assert!(client.spi_transfer(first, &request).await.is_err());
    assert_eq!(setup.spi.log().len(), sent, "nothing reached the board");
    // The rest goes on.
    let gpio = "pico-e660/gpio";
    client.acquire(gpio).await.expect("it is free");
    client.gpio_get(gpio, 7).await.expect("it works");

    let mut watch = client.watch().await.expect("it subscribes");
    setup.sysfs.unplug("1-2");
    plug(&setup.sysfs);
    setup.service.send(()).await.expect("the service runs");
    for _ in 0..2 {
        watch.next().await.expect("it is announced");
    }
    ready(&client, first).await;
    client.spi_transfer(first, &request).await.expect("works");
}

#[tokio::test]
async fn i2c_looks_for_devices_without_writing_and_repeats_nothing() {
    let setup = setup().await;
    // What the driver announces: no writes without data.
    setup.i2c.set_functions(0x0efe_0001);
    setup.i2c.add(0x76, &[(0xd0, &[0x60])]);
    let client = client(&setup.bus).await;
    let bus = "pico-e660/i2c";
    client.acquire(bus).await.expect("it is free");
    let scan = client.i2c_scan(bus).await.expect("it works");
    assert_eq!(scan.present, [0x76]);
    assert_eq!(scan.probed_by_reading.len(), 112);
    assert!(
        !setup
            .i2c
            .log()
            .iter()
            .any(|entry| entry.starts_with("Quick"))
    );

    let before = setup.i2c.log().len();
    setup.i2c.fail_with(Some(Errno::AGAIN));
    let request = I2cReadRequest {
        address: 0x76,
        register: 0xd0,
        register_bytes: 1,
        length: 1,
        clock_hz: 0,
    };
    let error = client.i2c_read(bus, request).await;
    let error = error.expect_err("another master won");
    assert!(error.message.contains("Another master"), "{error}");
    assert_eq!(setup.i2c.log().len(), before + 1, "it was not repeated");
}

#[tokio::test]
async fn its_serial_ports_refuse_the_speeds_that_it_changes() {
    let setup = setup().await;
    let client = client(&setup.bus).await;
    let settings = |baud| UartSettings {
        baud,
        data_bits: 8,
        parity: UartParity::None,
        stop_bits: 1,
    };
    for bus in ["uart1", "uart3", "uart5", "uart7"].map(|port| format!("pico-e660/{port}")) {
        client.acquire(&bus).await.expect("it is free");
        let error = client.uart_monitor(&bus, &settings(75)).await;
        let error = error.expect_err("it is too slow");
        assert!(error.message.contains("96 baud"), "{error}");
        let (port, _stream) = client
            .uart_monitor(&bus, &settings(96))
            .await
            .expect("opens");
        assert!(port.errors_available);
        client.release(&bus).await.expect("it is ours");
    }
    let error = client.acquire("pico-e660/uart9").await;
    assert_eq!(error.expect_err("not serial").code, ErrorCode::UnknownBus);
}
