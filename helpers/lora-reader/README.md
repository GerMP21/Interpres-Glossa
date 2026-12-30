# interpres-lora-reader

It reads what a board with the Meshtastic firmware says through its serial port, and gives the state of the board and what the nodes measure as lines of JSON. Interpres starts it: it is of no use by itself.

Its license is **GPL-3.0-only**, because its definitions come from [those of Meshtastic](https://github.com/meshtastic/protobufs). It is outside the workspace, and nothing of the rest is linked to it or copies from it. The reasons are in [ADR 0016](../../docs/adr/0016-the-lora-reader-is-a-separate-gpl-program.md).

It cannot ask the board to transmit. `src/orders.rs` has everything that it can say to it.

Its input is the port, already open. Each line of its output has an `event`:

| Event | Content |
|---|---|
| `board` | State of the board: `node`, `firmware`, `role`, `region`, `preset`, `bandwidth_khz`, `spread_factor`, `coding_rate`, `slot`, `frequency_mhz` and `transmits`. `null` is something that it did not say. |
| `telemetry` | `node`, `name`, `own`, `values`, `level_dbm`, `over_noise_db`, `hops`, `through_internet` and `board_time` |
| `other` | A message of the mesh that is not telemetry. It says neither what nor whose. |
| `damaged` | A message that was not whole |
| `end` | The last line. Its `reason` is `disconnected`, `restarted`, `blocked` if the board does not take what is sent, or an error of the system. |

`just lora-reader` runs its checks. Meshtastic® is a registered trademark of Meshtastic LLC, which has no relation to this program.
