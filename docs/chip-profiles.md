<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Chip profiles

A profile turns the registers of an I2C chip into values with units. [I2C](protocols/i2c.md#values-with-units) explains how to use one.

| Name | Chip | Values | Settings | Is something written? |
|---|---|---|---|---|
| `bme280` | Bosch BME280 | Temperature, pressure and humidity | | Only if it is asleep |
| `ina219` | TI INA219 | Current, and voltage of the shunt and of the supply | `shunt`: its resistor, in ohms | No |
| `ads1115` | TI ADS1115 | Voltage of one input | `input`, `range` | For each measurement |
| `sht31` | Sensirion SHT31 | Temperature and humidity | | For each measurement |
| `ds3231` | Maxim DS3231 | Date and time, and temperature | | No |

## Chips without an identifier

Only the BME280 says which chip it is. For the others, **you say it**, and an address alone proves nothing: an INA219 can have any address of the ADS1115 and the SHT31. So the result always says that the chip could not be confirmed, and Interpres checks what it can:

| Chip | What is checked |
|---|---|
| INA219 | Bits that always return to 0, and voltages that it cannot give |
| ADS1115 | That it keeps the configuration that was written. Another chip could too: it is the weakest. |
| SHT31 | The CRC of each value. Other sensors of the same maker pass it too. |
| DS3231 | A date that exists, and the bits that are always 0 |

If the check fails, no value is shown. The session keeps which chip you said and its settings, and the report repeats the notice.

## Add a chip

Profiles are in `crates/interpres-decoders/src/profiles`. The daemon does not know them, so it needs no changes.

1. Create a file for the chip. It says what to do on the bus, and a function calculates the values:

```rust
use interpres_decoders::profiles::{
    Block, Identity, Profile, Quantity, Reading, Recognition, Settings, Step, Values,
};

static THERMO1: Profile = Profile {
    name: "thermo1",
    title: "THERMO1",
    recognition: Recognition::Identifier(Identity {
        register: 0x0f,
        value: 0x42,
        others: &[(0x43, "THERMO2, which has another scale")],
    }),
    // What the chip cannot say. The user is asked for it, and it is never assumed.
    settings: &[],
    // A `Step::Write` is for chips that must be told to measure.
    steps: |_| vec![Step::Read(Block { name: "temperature", register: 0x00, length: 2 })],
    warning: None,
    calculate,
};

fn calculate(blocks: &[Vec<u8>], _: &Settings) -> Result<Values, String> {
    // The length of every block was already checked.
    let raw = i16::from_be_bytes([blocks[0][0], blocks[0][1]]);
    let temperature = Quantity {
        name: "Temperature",
        unit: "°C",
        reading: Reading::Number(f64::from(raw) / 256.0),
        range: (-55.0, 125.0),
        decimals: 2,
        mark: None,
        source: "0x00-0x01",
    };
    Ok(Values { quantities: vec![temperature], notices: Vec::new() })
}

let settings = THERMO1.settings(&[]).unwrap();
let values = THERMO1.values(&[vec![0x19, 0x80]], &settings).unwrap();
assert_eq!(values.quantities[0].value().unwrap(), "25.50");
assert!(THERMO1.values(&[vec![0x19]], &settings).is_err());
assert!(THERMO1.check_identity(0x43).unwrap_err().contains("THERMO2"));
```

2. Add it to `PROFILES` in `profiles.rs` and to the table above, and its datasheet to `SOURCES.md`.
3. Add the Spanish of its texts to `crates/interpres-common/src/chip_text.rs`. A test names the ones that are missing.
4. Write tests with the example of the datasheet. If it has none, calculate the expected value in another way.

Rules:

- **Choose an identifier register that is safe to read.** It is read before knowing which chip it is.
- A chip without an identifier uses `Recognition::Content`, with the reason and a function that rejects what the chip cannot have.
- Return an error if the bytes cannot come from a working chip, `Reading::Missing` for what was not measured, and a `Mark` for a value at the end of its scale. Never invent a value.
- A `Step::Write` is a write, so the user sees `explanation` and has to allow it. Use one only if the chip cannot measure without it.
- The registers must be numbered with 8 bits.
