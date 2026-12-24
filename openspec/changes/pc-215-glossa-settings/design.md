# Design

## Context

Flags are in `/etc/interpres/flags.toml`, which belongs to root, and the daemon reads them when it starts. Glossa already receives their state in the capabilities. The voltage is declared for each circuit.

## Goals / Non-Goals

**Goals:**

- Everything is readable with one hand on a phone.
- Settings never answer a safety question for the user.

**Non-Goals:**

- Changing flags from Glossa, editing permissions or remote configuration.

## Decisions

### Flags are shown, not changed

Turning on CAN or Modbus is a deliberate act of whoever manages the computer. Glossa shows the exact line and the command that restarts the service, ready to copy.

### The usual voltage only preselects

The dialog still appears and must be confirmed for each circuit. A default that skipped it would break the rule that every write declares its voltage.

### The renderer applies at the next start

GTK chooses it before the first window, so Glossa reads its preferences first. An explicit `GSK_RENDERER` or `--renderer` wins over the preference.

Glossa leaves its process number in its cache directory before it starts GTK, and removes it after the first frame. A number that stays, of a process that no longer runs, means that the start failed.

## Risks / Trade-offs

- [A renderer that does not work leaves Glossa unusable] → If the previous start did not finish, start with the automatic choice and say so.
