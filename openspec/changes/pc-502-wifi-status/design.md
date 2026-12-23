# Design

## Context

NetworkManager is active and iwd inactive on this PC. NetworkManager reports strength as a percentage and limits how often it scans.

## Goals / Non-Goals

**Goals:**

- Work without additional daemon privileges.

**Non-Goals:**

- Monitor mode, passwords, connecting to networks or attacks.

## Decisions

### NetworkManager as the first source

Also expected on the phone's graphical interface. Using nl80211 directly would need more privileges to start scans.

### Read dBm through nl80211 when available without privilege

It is a separate field and does not replace the percentage.

### Fake NetworkManager for tests

A test D-Bus service gives fixed results without modifying the PC's network.

## Risks / Trade-offs

- [The scan returns old results] → Show each result's age and the service's limit.
