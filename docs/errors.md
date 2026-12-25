<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Errors

Codes are stable; texts are not. Every error says what failed, on which bus and what to do. If it comes from the kernel, it also includes the kernel's own message and number.

| Code | D-Bus name | Meaning |
|---|---|---|
| `daemon_unavailable` | `eco.interpres.Error.DaemonUnavailable` | The daemon is not running or did not answer |
| `incompatible_version` | `eco.interpres.Error.IncompatibleVersion` | Client and daemon use different major versions |
| `permission_denied` | `eco.interpres.Error.PermissionDenied` | The user may not do this, or the system does not let the daemon use the device |
| `unknown_bus` | `eco.interpres.Error.UnknownBus` | The bus does not exist |
| `not_acquired` | `eco.interpres.Error.NotAcquired` | The client operated a bus that it does not have |
| `busy` | `eco.interpres.Error.Busy` | Another client, program or kernel driver uses the bus, or another master speaks on a Modbus network |
| `degraded` | `eco.interpres.Error.Degraded` | An operation that timed out is still blocked in the kernel. Nothing was sent. |
| `unsupported` | `eco.interpres.Error.Unsupported` | The bridge cannot do what was requested |
| `no_response` | `eco.interpres.Error.NoResponse` | No device answered |
| `timeout` | `eco.interpres.Error.Timeout` | There was no result in time, so the outcome is unknown |
| `disconnected` | `eco.interpres.Error.Disconnected` | The bridge was disconnected, so the operation was not confirmed |
| `not_recorded` | `eco.interpres.Error.NotRecorded` | The [session](sessions.md) could not be written. The message says whether something was sent. |
| `session_open` | `eco.interpres.Error.SessionOpen` | A session with a name is already open |
| `voltage_required` | `eco.interpres.Error.VoltageRequired` | The [voltage of the circuit](security.md#what-every-write-needs) was not declared. Nothing was sent. |
| `confirmation_required` | `eco.interpres.Error.ConfirmationRequired` | The write needs its own confirmation, such as one to a memory. Nothing was sent. |
| `bus_failure` | `eco.interpres.Error.BusFailure` | The kernel reported another failure, or a Modbus device refused or sent a corrupt answer |
| `internal` | `eco.interpres.Error.Internal` | Any failure without a more specific code |

On D-Bus, an error carries the message, the bus (empty if none), what to do and the kernel's error number (0 if none). The client library creates `daemon_unavailable` and `incompatible_version` itself.

## No response is not a faulty device

`no_response` means that nothing answered at that address. The cause may be the address, the power, the wiring or the device.

**The CP2112 cannot tell silence from a stuck bus:** its kernel driver returns `ETIMEDOUT` in both cases, and the error says so. The MCP2221 returns `ENXIO` only when nobody answers.
