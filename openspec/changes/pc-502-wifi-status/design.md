# Design

## Context

NetworkManager is active and iwd inactive on this PC. NetworkManager reports strength as a percentage and limits how often it scans.

## Goals / Non-Goals

**Goals:**

- Work without additional daemon capabilities.

**Non-Goals:**

- Monitor mode, passwords, connecting to networks or attacks.

## Decisions

### NetworkManager as the first source

Also expected on the phone's graphical interface. Using nl80211 directly would need more privileges to start scans.

### Read dBm through nl80211 when available without privilege

It is a separate field and does not replace the percentage.

Checked on this PC on 2026-12-24: `GET_SCAN` and `GET_STATION` answer an unprivileged program. The first covers every access point with its age. The second is fresh for the connected one. A small netlink reader needs no new dependency.

### A polkit rule for scans only

NetworkManager asks for an administrator when the program has no session (`org.freedesktop.NetworkManager.wifi.scan`, `allow_any=auth_admin`), and a system service has none. `packaging/polkit/50-interpres.rules` permits that action to the `interpres` user, and no other. Without the rule, `wifi scan` shows what is already known with its age, and says that the scan was refused.

### Tracking reads once per request

Each reading is its own recorded operation, `wifi.signal`, and the client chooses the interval. NetworkManager updates a signal every few seconds, so a stream adds nothing. The connected access point is never scanned for, because a scan interrupts the connection. Another one causes a scan every 10 seconds at most.

### Fake NetworkManager for tests

A test D-Bus service gives fixed results without modifying the PC's network.

## Risks / Trade-offs

- [The scan returns old results] → Show each result's age and the service's limit.
