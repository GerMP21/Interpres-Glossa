<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# interpres-decoders

Decoders for I2C, SPI, UART, CAN, J1939, ISOBUS, Modbus RTU, SPI flash and Bluetooth Low Energy. They take bytes, frames or levels and say what they mean. They open nothing, so the same code reads live traffic and recordings.

```rust
use interpres_decoders::{
    can::parse_candump,
    j1939::{Assembler, Event, Table, Value},
};

let (time_ns, _, frame) = parse_candump("(0.000000) can0 18FEEE00#6EFFFFFFFFFFFFFF").unwrap();
for event in Assembler::default().add(time_ns, &frame) {
    let Event::Message(message) = event else { continue };
    for parameter in Table::base().of(message.header.pgn) {
        if let Value::Number(number) = parameter.value(&message.data) {
            println!("{}: {} {}", parameter.name, parameter.format(number), parameter.unit);
        }
    }
}
```

```text
Engine coolant temperature: 70 °C
```

## What to expect

- Values are never decoded from incomplete or damaged data. The result says what is wrong instead.
- The table of J1939 only has parameters from documents that engine manufacturers publish. The complete list belongs to SAE. You can add your own with `Table::add` or `Table::add_definitions`.
- Everything was written from specifications, never from the code of other decoders. [`SOURCES.md`](SOURCES.md) says which.

## Without the standard library

Disable the default features. An allocator is still needed. This leaves out the tables in TOML, so firmware gives its definitions with `Table::add_definitions` and `modbus::Map::new`.

```toml
interpres-decoders = { version = "0.1", default-features = false }
```

## License

MIT or Apache-2.0, at your choice.
