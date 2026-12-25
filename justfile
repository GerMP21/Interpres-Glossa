# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: GPL-3.0-or-later

# Extra options for `cargo audit`, such as `--no-fetch` when offline.
audit_flags := env("AUDIT_FLAGS", "")

# List the available recipes.
default:
    @just --list

# Run every check, fastest first.
check: fmt reuse session-format deny audit clippy no-sim-release test

# Check formatting.
fmt:
    cargo fmt --all --check

# Check that every file states its copyright and license.
reuse:
    reuse lint --quiet || { reuse lint; exit 1; }

# Read the sample sessions with a program written only from the specification.
session-format:
    python3 tests/session-format/read.py --check tests/data/sessions

# Check dependency licenses and sources.
deny:
    cargo deny --workspace check bans licenses sources
    cargo deny --manifest-path crates/interpres-decoders/Cargo.toml --config deny-permissive.toml check bans licenses sources
    cargo deny --manifest-path crates/interpres-client/Cargo.toml --config deny-permissive.toml check bans licenses sources

# Check dependencies for known vulnerabilities.
audit:
    cargo audit {{ audit_flags }}

# Lint the whole workspace, including Glossa.
clippy:
    nice -n 19 cargo clippy --workspace --all-targets --locked -- -D warnings

# Check that a release build with simulated devices is impossible.
no-sim-release:
    ! nice -n 19 cargo check --quiet --release --locked -p interpres --features sim 2>/dev/null
    nice -n 19 cargo check --quiet --release --locked -p interpres
    nice -n 19 cargo check --quiet --release --locked -p interpres --no-default-features

# Run the tests of the whole workspace.
test:
    nice -n 19 cargo test --workspace --locked

# Compare every screen of Glossa with its reference picture.
screenshots:
    nice -n 19 cargo test --locked -p glossa --test ui -- tour_pictures

# Replace the reference pictures that changed. Look at them before you commit.
screenshots-update:
    UPDATE_SCREENSHOTS=1 nice -n 19 cargo test --locked -p glossa --test ui -- tour_pictures
    git status --short crates/glossa/tests/screenshots

# Run the daemon, CLI and library tests in an unprivileged container.
docker-test:
    tests/docker/run tests/docker/check-isolation
    tests/docker/run tests/docker/check-service
    tests/docker/run cargo test --locked --offline -- --include-ignored
    tests/docker/check-network
    tests/docker/check-capabilities
