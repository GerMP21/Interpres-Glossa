# Design

## Context

Screens were tested individually. The real M2 bench needs the hardware from `pc-016`.

## Goals / Non-Goals

**Goals:**

- Close M2 with evidence from simulation and hardware.

**Non-Goals:**

- Smoothness on the OnePlus 6.

## Decisions

### Screenshots in a headless compositor

Rendering depends on GTK, libadwaita and the fonts, so the references record their versions and are only compared where these are the same. Elsewhere the test says that it did not compare. They were made on this computer and not in the CI container, which must not be built here. `just screenshots` compares, and `just screenshots-update` replaces the ones that changed. Times and dates become zeros in both.

### One tour for every check

The same tour opens every screen in both languages, at both widths, at 200 percent and in high contrast. On each one, it checks that everything fits, that every control has a name and that the keyboard reaches it.

The compositor has no keyboard, so the tests move the focus as GTK does with Tab, and cannot see how the focus looks. The guided review covers that.

### Announcements

A single function announces, so the tests can listen. Notes of live data are limited to one every ten seconds, and the newest one is never lost.

### Small tolerance and human review

Up to 20 pixels may differ. Changing references requires seeing the difference; they are never updated automatically.

## Risks / Trade-offs

- [GTK4 accessibility tests are limited] → Combine automated name and role checks with a guided review using Orca.
