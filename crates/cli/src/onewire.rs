// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `onewire` commands.

use clap::Subcommand;
use interpres_client::{ApiError, Client, OneWireSearch, OneWireStatus, OneWireTemperature};
use interpres_common::onewire::celsius;

use crate::{
    agent::Agent,
    i2c::{declare, millivolts},
    notice,
    output::Report,
};

#[derive(Subcommand)]
pub enum OneWire {
    /// Say whether the bus is on, and how to turn it on. Nothing is sent.
    Show {
        /// Bus from `bridges`, such as `pico-e660/onewire`.
        bus: String,
    },
    /// Look for devices once, after a confirmation.
    Search {
        /// Bus from `bridges`, such as `pico-e660/onewire`.
        bus: String,
        /// Voltage of the circuit: 3.3 or 5.
        #[arg(long, value_parser = millivolts)]
        voltage: Option<u32>,
    },
    /// Measure once with a DS18B20, after a confirmation.
    Read {
        /// Bus from `bridges`, such as `pico-e660/onewire`.
        bus: String,
        /// Number from `onewire search`, such as `28-0403020164ff`.
        number: String,
        /// Voltage of the circuit: 3.3 or 5.
        #[arg(long, value_parser = millivolts)]
        voltage: Option<u32>,
    },
}

pub async fn execute(client: &Client, command: &OneWire) -> Result<Report, ApiError> {
    match command {
        OneWire::Show { bus } => {
            notice::acquire(client, bus).await?;
            Ok(Report::OneWire(client.onewire_describe(bus).await?))
        }
        OneWire::Search { bus, voltage } => {
            notice::acquire(client, bus).await?;
            declare(client, bus, *voltage).await?;
            let _agent = Agent::start();
            Ok(Report::OneWireSearch(client.onewire_search(bus).await?))
        }
        OneWire::Read {
            bus,
            number,
            voltage,
        } => {
            notice::acquire(client, bus).await?;
            declare(client, bus, *voltage).await?;
            let _agent = Agent::start();
            let temperature = client.onewire_measure(bus, number).await?;
            Ok(Report::Temperature(temperature))
        }
    }
}

pub fn status_text(status: &OneWireStatus) -> String {
    match (status.on, status.problem.is_empty()) {
        (true, true) => "The 1-Wire bus is on.\n".into(),
        (true, false) => format!("The 1-Wire bus is on, but {}.\n", status.problem),
        (false, _) => format!(
            "The 1-Wire bus is off, and its pin is GPIO. To turn it on, until the board is \
             disconnected:\n  echo 1 | sudo tee {}\n",
            status.switch
        ),
    }
}

pub fn search_text(search: &OneWireSearch) -> String {
    if search.devices.is_empty() {
        return "No response observed. Check the pull-up resistor of 4.7 kΩ, the supply of the \
                devices, and that the line is not shorted.\n"
            .into();
    }
    let lines = search.devices.iter().map(|device| {
        let model = if !device.valid {
            "its number arrived damaged; search again".into()
        } else if device.model.is_empty() {
            format!("family {:02x}, which cannot be read", device.family)
        } else {
            device.model.clone()
        };
        format!("{}  {model}\n", device.number)
    });
    lines.collect()
}

pub fn temperature_text(temperature: &OneWireTemperature) -> String {
    let bits = temperature.resolution_bits;
    let mut text = format!(
        "{} ({} bits)\n",
        celsius(temperature.celsius, bits),
        temperature.resolution_bits
    );
    if temperature.may_be_initial {
        text.push_str(
            "Exactly 85 °C is also what a DS18B20 has when it did not measure, for example \
             because it lost its supply. Measure again.\n",
        );
    }
    text
}
