<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# interpres-client

Types and D-Bus client of Interpres, a Linux daemon that works with I2C, SPI, UART, GPIO, CAN, Modbus, Bluetooth and network devices through USB bridges.

The daemon is the only one that opens the hardware, and it decides what is allowed: each write needs a declared voltage and a confirmation of the user, CAN is never transmitted, and Modbus is never written. A program with this library cannot avoid that.

```rust,no_run
use interpres_client::{ApiError, Client};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), ApiError> {
    let client = Client::connect().await?;
    for bridge in client.bridges().await? {
        println!("{}: {}", bridge.id, bridge.model);
    }
    Ok(())
}
```

- Each error has a code, what happened and what to do about it.
- After a timeout the result is unknown. **Never repeat a write by yourself.**
- The `remote` feature adds the client of the read-only network API.

The version of the API is `API_VERSION`, apart from the version of this library. The daemon refuses a client that it cannot serve.

## License

MIT or Apache-2.0, at your choice.
