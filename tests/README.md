<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Tests

Integration tests that do not belong to a single crate. Unit tests live next to the code they test.

Tests must never load kernel modules or touch internal buses on the host.
