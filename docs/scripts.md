<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Scripts

A script is a text file with operations to repeat, such as the same check on ten boards. It has the lines of the [interactive mode](cli-syntax.md) and four more words.

```script
# Is it a BME280, and does it answer?
bus i2c
[0x76 0xd0 r]
expect 0x60

# Measure once
voltage 3.3
[0x76 0xf4 0x27]
wait 10ms
[0x76 0xf7 r:8]
```

```console
$ interpres-cli script check bme280.txt
The script is valid and has 7 steps.
It writes once:
  line 8    i2c  [0x76 0xf4 0x27]  (3.3 V)
$ interpres-cli script run bme280.txt --yes
   2  bus i2c
      mcp2221-0001/i2c
   3  [0x76 0xd0 r]
      60
   4  expect 0x60
      It is the expected value.
   7  voltage 3.3
   8  [0x76 0xf4 0x27]
      Wrote 2 bytes to 0x76.
   9  wait 10ms
  10  [0x76 0xf7 r:8]
      65 5a c0 7e ed 00 6d 60
```

Glossa also saves and runs them, in **Scripts**.

## Words

| Line | What it does |
|---|---|
| `bus i2c` | Takes the only connected bus of `i2c`, `gpio`, `adc`, `spi`, `onewire` or `pwm`, and leaves the current one |
| `bus mcp2221-0001/i2c` | Takes that bus |
| `wait 100ms` | Waits. It can also be in seconds, such as `2s`, up to an hour. |
| `expect 0x60` | Fails if the last answer is another one |
| `allow-fail LINE` | Continues if the device fails |
| `# text` | A comment, also after a line |

The other lines are `[...]`, `memory [...]`, `checked [...]`, `chip`, `scan`, `list`, `get`, `set`, `round`, `watch`, `release`, `read` and `voltage`, as in the [interactive mode](cli-syntax.md). There are no variables or loops. For more than this, use the CLI with `--json` from a programming language.

If there are several buses of a protocol, choose one with `--bus mcp2221-0001/i2c`. Do not write paths such as `/dev/i2c-7`: their numbers change.

`watch 6 7 rising 2s` counts the [edges](protocols/gpio.md#watch-every-edge) of the lines 6 and 7 during two seconds, up to `60s`. Without `rising` or `falling`, it counts both.

In a `pwm` bus, `set 0 20ms 1.5ms` starts a [signal](protocols/pwm.md) with that period and that pulse. The confirmation of the script has the values that the bridge can really make.

## Compare

| After | Write |
|---|---|
| A read of N bytes | Those N bytes: `expect 0x60 0x01` |
| `get` | `expect high` or `expect low` |
| `read`, in volts | Both ends of the range: `expect 0.5..0.8` |
| `measure`, in degrees | The same: `expect -15..-5` |

```script
bus gpio
get 0
expect low

bus adc
read 0
expect 0.5..0.8
```

A voltage without a known reference, or at the end of the scale, is never the expected one. Neither is a [doubtful 85 °C](protocols/one-wire.md#when-there-is-no-temperature).

## Failures

**A script stops at its first failure.** The error says the line and how many steps did not run. Nothing is tried again.

`allow-fail` is for a device that may not be there:

```script
bus i2c
allow-fail [0x77 0xd0 r]
expect 0x60
[0x76 0xd0 r]
```

An `expect` after a failure that was allowed does not compare anything, and says so.

It only allows failures of the device. The script always stops if the bridge is disconnected, if a write is not authorized or recorded, or if **the outcome of a write is unknown**.

## Writes

- The whole file is checked before the first operation.
- Every write is listed first, with its bus and voltage, and needs your acceptance: `y` in a terminal, or `--yes`.
- Each write also needs its usual [authorization](security.md), and it is recorded as any other.
- `voltage` must be before the first write of each bus. **It says what somebody measured: measure your circuit before you accept it.** It does not change anything in the bridge.
- Outputs return to inputs when the script ends, takes another bus or fails.

Read a script that you did not write before you run it. One with invisible characters is rejected.

## Results

With `--json`, each step is a line with `line`, `command`, `state` (`done`, `matched`, `not_compared` or `failed`) and `answer`, which is the same as that of the command alone. The [exit code](cli.md#exit-codes) is that of the failure: 5 if the device failed or the value was another one, 2 if the script is wrong.
