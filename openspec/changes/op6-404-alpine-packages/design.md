# Design

## Context

Nura's Phosh and GNOME images use systemd, and Sxmo uses OpenRC. A phone has more internal I2C buses than the PC, and they carry the power chip and the battery.

## Goals / Non-Goals

**Goals:**

- The phone's packages have the same defaults and permissions as those of the PC.

**Non-Goals:**

- Submitting to Alpine or pmaports, whose place is an open question, or supporting other phones.

## Decisions

### Build with Alpine's Rust, `cargo auditable` and a frozen lock

It is Alpine's practice and links dynamically, unlike the cross build of `pc-902`.

### OpenRC gives only `CAP_NET_ADMIN`

If its version cannot do it for another user, a small helper configures the CAN interface and nothing else, as the PRD allows.

### Internal buses are excluded because nothing includes them

The rules only name known USB bridges. The test lists every bus of the phone and checks that the daemon's user cannot open any internal one, without opening them.

## Risks / Trade-offs

- [An update of Nura changes D-Bus or polkit] → Repeat the installation test with each stable version of Nura.
