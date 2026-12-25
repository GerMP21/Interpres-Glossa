<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Chip profiles

A profile turns the registers of an I2C chip into values with units. [I2C](protocols/i2c.md#values-with-units) explains how to use one.

| Name | Chip | Values |
|---|---|---|
| `bme280` | Bosch BME280 | Temperature, pressure and humidity |

## Add a chip

Profiles are in `crates/interpres-decoders/src/profiles`. The daemon does not know them, so it needs no changes.

1. Create a file for the chip. It describes what to read, and a function calculates the values:

```rust
use interpres_decoders::profiles::{Block, Identity, Profile, Quantity};

static THERMO1: Profile = Profile {
    name: "thermo1",
    title: "THERMO1",
    identity: Identity {
        register: 0x0f,
        value: 0x42,
        others: &[(0x43, "THERMO2, which has another scale")],
    },
    // Chips that must be told to measure need a `Start`, which is a write.
    start: None,
    blocks: &[Block { name: "temperature", register: 0x00, length: 2 }],
    calculate,
};

fn calculate(blocks: &[Vec<u8>]) -> Result<Vec<Quantity>, String> {
    // The length of every block was already checked.
    let raw = i16::from_be_bytes([blocks[0][0], blocks[0][1]]);
    Ok(vec![Quantity {
        name: "Temperature",
        unit: "°C",
        value: Some(f64::from(raw) / 256.0),
        range: (-55.0, 125.0),
        source: "0x00-0x01",
    }])
}

let values = THERMO1.values(&[vec![0x19, 0x80]]).unwrap();
assert_eq!(values[0].value, Some(25.5));
assert!(THERMO1.values(&[vec![0x19]]).is_err());
assert!(THERMO1.check_identity(0x43).unwrap_err().contains("THERMO2"));
```

2. Add it to `PROFILES` in `profiles.rs` and to the table above.
3. Write tests with the example of the datasheet. If it has none, calculate the expected value in another way.

Rules:

- **Choose an identifier register that is safe to read.** It is read before knowing which chip it is.
- Return an error if the bytes cannot come from a working chip, and `None` for what was not measured. Never invent a value.
- A `Start` is a write, so the user sees `explanation` and has to allow it. Use one only if the chip cannot measure without it.
- The registers must be numbered with 8 bits.
