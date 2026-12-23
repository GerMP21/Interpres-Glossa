# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: GPL-3.0-or-later

# Extra options for `cargo audit`, such as `--no-fetch` when offline.
audit_flags := env("AUDIT_FLAGS", "")

# List the available recipes.
default:
    @just --list

# Run every check, fastest first.
check: fmt reuse deny audit clippy test

# Check formatting.
fmt:
    cargo fmt --all --check

# Check that every file states its copyright and license.
reuse:
    reuse lint --quiet || { reuse lint; exit 1; }

# Check dependency licenses and sources.
deny:
    cargo deny --workspace check bans licenses sources

# Check dependencies for known vulnerabilities.
audit:
    cargo audit {{ audit_flags }}

# Lint the whole workspace, including Glossa.
clippy:
    nice -n 19 cargo clippy --workspace --all-targets --locked -- -D warnings

# Run the tests of the whole workspace.
test:
    nice -n 19 cargo test --workspace --locked

# Run the daemon, CLI and library tests in an unprivileged container.
docker-test:
    tests/docker/run tests/docker/check-isolation
    tests/docker/run tests/docker/check-service
    tests/docker/run cargo test --locked --offline
