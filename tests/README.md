<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: GPL-3.0-or-later
-->

# Tests

Integration tests that do not belong to a single crate. Unit tests live next to the code they test.

Tests must never load kernel modules or touch internal buses on the host.
