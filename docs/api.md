<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: GPL-3.0-or-later
-->

# Interpres API

Interpres publishes its API on the D-Bus system bus. Rust programs should use `interpres_api::Client`, which checks versions and errors.

| | |
|---|---|
| Bus name | `eco.interpres` |
| Object | `/eco/interpres` |
| Interface | `eco.interpres.Daemon` |

The name is provisional until the project has a domain.

## Version

```bash
busctl --system call eco.interpres /eco/interpres eco.interpres.Daemon GetApiVersion
```

```
qq 1 0
```

The two numbers are the major and minor version of the API, not of the program. **Call this first, and stop if the major version is not the one you were written for.** This method will keep its form in every version. Changing the fields of any other type raises the major version.

## Capabilities

```bash
busctl --system call eco.interpres /eco/interpres eco.interpres.Daemon GetCapabilities
```

```
(qq)sa(ss)a(ss) 1 0 "0.1.0-dev" 0 7 "usb_bridges" "not_compiled" "logic_analyzer" "not_compiled" "ble" "not_compiled" "ch347" "not_compiled" "net_api" "not_compiled" "can_listen" "not_compiled" "modbus_read" "not_compiled"
```

In order: API version, program version, buses (identifier and protocol) and flags (name and state). No bus or feature is implemented yet, so the bus list is empty and no flag is compiled.

| Flag state | Meaning |
|---|---|
| `on` | Available |
| `off` | In the program, but disabled |
| `not_compiled` | Not in this program; the configuration cannot enable it |

Flags are read from `/etc/interpres/flags.toml` when the daemon starts. A missing file or flag means the default. An unknown name or an invalid value stops the daemon with an error that names it.

## All methods

```bash
busctl --system introspect eco.interpres /eco/interpres eco.interpres.Daemon
```

## Errors

Error names are stable; texts are not. Each error carries three strings: the message, the bus where it happened (empty if none) and what to do about it.

| Code | D-Bus name | Meaning |
|---|---|---|
| `daemon_unavailable` | `eco.interpres.Error.DaemonUnavailable` | The daemon is not running or did not answer |
| `incompatible_version` | `eco.interpres.Error.IncompatibleVersion` | Client and daemon use different major versions |
| `internal` | `eco.interpres.Error.Internal` | Any failure without a more specific code |

The client library creates the first two itself; the daemon does not send them.
