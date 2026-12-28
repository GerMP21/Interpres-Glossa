// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! PWM signals of a Raspberry Pi Pico.

use std::sync::Arc;

use adw::prelude::*;
use interpres::{
    pwm::Waveform,
    sim::{I2cBus, PwmChip},
};

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("pwm_only_changes_when_it_is_applied", ENGLISH, servo),
    ("pwm_warns_in_spanish", SPANISH, spanish),
];

const SERVO: Waveform = Waveform {
    period_ns: 20_000_000,
    pulse_ns: 1_500_000,
};

fn open(chip: &PwmChip) -> (Equipment, User) {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_pico("1-2", "0015", 0);
    let drivers = ["pico-i2c", "dln2-spi", "pico-gpio", "pico-adc"];
    equipment.sysfs.load_pico("1-2", drivers, 9);
    equipment.sysfs.pico_pwm("1-2", true);
    let chip = chip.clone();
    let mut adapters = I2cBus::new().adapters();
    adapters.pwm = Arc::new(move |_| Box::new(chip.adapter()));
    equipment.start("pico = true", adapters);
    let user = User::start(&equipment, 360);
    user.press("PWM");
    (equipment, user)
}

/// The slider that can be seen.
fn slider(user: &User) -> gtk::Scale {
    let widgets = user.widgets().into_iter();
    let mut scales = widgets.filter_map(|own| own.downcast::<gtk::Scale>().ok());
    scales.find(|own| own.is_mapped()).expect("it is there")
}

fn servo() {
    let chip = PwmChip::default();
    let (_equipment, user) = open(&chip);
    user.press("Channel 0 · GP2 · same period as channel 1");
    user.expect("1.5 ms every 20 ms (50 Hz, 7.5 %)");
    user.expect("Off");
    slider(&user).set_value(10.0);
    user.expect("2 ms every 20 ms (50 Hz, 10 %)");
    slider(&user).set_value(7.5);
    user.expect("1.5 ms every 20 ms");
    user.press("Apply");
    user.press("3.3 V");
    user.expect("Channel 0 will make 1.5 ms every 20 ms");
    user.expect("It goes on while the computer sleeps");
    user.press("Cancel");
    user.rest();
    assert!(chip.log().is_empty(), "nothing before the confirmation");

    user.press("Apply");
    user.press("Turn on");
    user.expect("On: 1.5 ms every 20 ms");
    user.expect("Nobody measured them");
    user.expect("Active outputs. pico-e660/pwm: 0");
    assert_eq!(chip.on(), [(0, SERVO)]);
    user.expect_usable();
    user.expect_no_overflow();
    user.picture("pwm-360");

    // Moving it does not change the signal, and the difference can be seen.
    slider(&user).set_value(5.0);
    user.expect("Not applied: 1 ms every 20 ms");
    user.expect("On: 1.5 ms every 20 ms");
    user.rest();
    assert_eq!(chip.on(), [(0, SERVO)]);
    assert_eq!(chip.log().len(), 1, "{:?}", chip.log());

    // The notice stays in another page, and turns off everything.
    user.back();
    user.press("GPIO");
    user.expect("Active outputs. pico-e660/pwm: 0");
    user.press("Release all");
    user.expect_gone("Active outputs");
    assert!(chip.on().is_empty());
}

fn spanish() {
    let chip = PwmChip::default();
    let (_equipment, user) = open(&chip);
    user.press("Canal 0 · GP2 · mismo período que el canal 1");
    user.press("Aplicar");
    user.press("3.3 V");
    user.expect("Sigue mientras la computadora está suspendida");
    user.press("Encender");
    user.expect("Encendido: 1.5 ms cada 20 ms");
    user.expect("Nadie los midió");
    user.expect_usable();
}
