# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: MIT OR Apache-2.0

# Extra options for `cargo audit`, such as `--no-fetch` when offline.
audit_flags := env("AUDIT_FLAGS", "")

# List the available recipes.
default:
    @just --list

# Run every check, fastest first.
check: fmt reuse docs session-format deny audit clippy no-sim-release test separation lora-reader

# Check formatting.
fmt:
    cargo fmt --all --check

# Check that every file states its copyright and license.
reuse:
    reuse lint --quiet || { reuse lint; exit 1; }

# Check the links of the documentation, and that the wiki can be made from it. The tests
# check its commands and references.
docs:
    docs/check
    docs/make-wiki

# Read the sample sessions with a program written only from the specification.
session-format:
    python3 tests/session-format/read.py --check tests/data/sessions

# Check dependency licenses and sources.
deny:
    cargo deny --workspace check bans licenses sources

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

# Check that sigrok, rtl-sdr and rtl_433 stay outside our programs, and that the two libraries depend on no
# other crate of ours. It looks at what `just test` built.
separation:
    cargo tree --workspace --edges all --prefix none --locked > target/tree.txt
    ! grep -iE '^(lib)?(sigrok|oxrok|rtl[-_]?(sdr|433))' target/tree.txt
    for name in interpres interpres-cli interpres-ble-capture glossa; do ldd "target/debug/$name" || exit 1; done > target/linked.txt
    ! grep -iE 'sigrok|rtl[-_]?(sdr|433)' target/linked.txt
    cargo tree -p interpres-decoders --edges all --prefix none --locked > target/tree.txt
    ! grep -F '{{ justfile_directory() }}/' target/tree.txt | grep -v '^interpres-decoders '
    cargo tree -p interpres-client --edges all --prefix none --locked > target/tree.txt
    ! grep -F '{{ justfile_directory() }}/' target/tree.txt | grep -v '^interpres-client '

# Compare every screen of Glossa with its reference picture.
screenshots:
    nice -n 19 cargo test --locked -p glossa --test ui -- tour_pictures

# Replace the reference pictures that changed. Look at them before you commit.
screenshots-update:
    UPDATE_SCREENSHOTS=1 nice -n 19 cargo test --locked -p glossa --test ui -- tour_pictures
    git status --short crates/glossa/tests/screenshots

# Check the reader of LoRa boards, a separate program under the GPL with its own dependencies.
# Nothing of the workspace may use it, and it may not use anything of the workspace.
lora-reader:
    ! grep -rn 'helpers/' --include=Cargo.toml --include='*.rs' Cargo.toml crates tests
    ! grep -nE '^(interpres|glossa)|path *=' helpers/lora-reader/Cargo.toml
    cd helpers/lora-reader && cargo fmt --check
    cd helpers/lora-reader && cargo deny check bans licenses sources
    cd helpers/lora-reader && cargo audit {{ audit_flags }}
    cd helpers/lora-reader && nice -n 19 cargo clippy --all-targets --locked --target-dir ../../target/lora-reader -- -D warnings
    cd helpers/lora-reader && nice -n 19 cargo test --locked --target-dir ../../target/lora-reader

# Run the daemon, CLI and library tests in an unprivileged container.
docker-test:
    tests/docker/run tests/docker/check-isolation
    DOCKER_TIMEOUT=1200 tests/docker/run tests/docker/check-service
    DOCKER_TIMEOUT=1800 tests/docker/run cargo test --locked --offline -- --include-ignored
    tests/docker/check-network
    tests/docker/check-capabilities

# Check the kernel interfaces in a disposable VM. Nothing of it reaches this computer.
# Arguments choose cases by a part of their name, such as `just vm-test can`.
vm-test *CASES:
    tests/vm/build
    tests/vm/check-runner
    VM_SYSTEMD=1 VM_TIMEOUT=600 tests/vm/run tests/vm/guest/run-cases {{ CASES }}

# Build the Arch packages in a clean container. With `--without-glossa`, without GTK.
packages *OPTIONS:
    packaging/arch/build {{ OPTIONS }}

# Install, upgrade and remove the packages in a disposable VM.
package-test:
    VM_SYSTEMD=1 VM_TIMEOUT=300 tests/vm/run tests/vm/guest/check-packages

# Follow the README of the CH347 module with the real DKMS, in a disposable VM for each
# kernel. It compiles inside, so each part takes up to 10 minutes. A part is `readme` or `package`.
dkms-test KERNEL=`uname -r` *PART="readme package":
    tests/vm/get-dkms
    for part in {{ PART }}; do VM_KERNEL={{ KERNEL }} VM_SYSTEMD=1 VM_TIMEOUT=580 tests/vm/run tests/vm/guest/check-dkms "$part" || exit 1; done

# Build the Alpine packages in target/alpine, in a clean container.
alpine-packages *OPTIONS:
    packaging/alpine/build {{ OPTIONS }}

# Compile Glossa for the phone and open it with QEMU, without a screen.
glossa-arm:
    packaging/alpine/check-glossa-arm

# Install, upgrade and remove them in a disposable VM with Alpine and OpenRC.
alpine-package-test:
    docker build --quiet --target alpine-disk --output target/alpine-disk packaging/alpine
    VM_DISK=target/alpine-disk/system.squashfs VM_SYSTEMD=openrc VM_TIMEOUT=300 tests/vm/run tests/vm/guest/check-alpine-packages

# Write the references of the API and the commands again, after changing any.
reference:
    UPDATE_REFERENCE=1 nice -n 19 cargo test --locked -p interpres --test reference
    UPDATE_REFERENCE=1 nice -n 19 cargo test --locked -p interpres-cli --bins the_reference

# Make the manual in target/manual, with the mdBook of a container.
manual:
    docker build --quiet --target publish --tag interpres-publish tests/docker
    mkdir -p target
    docker run --rm --user "$(id -u):$(id -g)" --network none --volume "$PWD:/src" interpres-publish mdbook build
    # mdBook copies everything next to the pages. These documents are private.
    rm -rf target/manual/pdfs

# Prepare the GitHub wiki in target/wiki, a copy of it, and show what changes. It sends
# nothing: look at it, and then commit and push from there.
wiki:
    test -d target/wiki || git clone --quiet https://github.com/GerMP21/Interpres-Glossa.wiki.git target/wiki
    git -C target/wiki remote set-url --push origin "$(git remote get-url --push origin | sed 's/\.git$//').wiki.git"
    git -C target/wiki pull --quiet --ff-only
    docs/make-wiki target/wiki "$(git describe --always --dirty)"
    git -C target/wiki status --short

# Compile for the phone, aarch64 with musl, and run its tests with QEMU.
phone-test:
    DOCKER_STAGE=cross DOCKER_TIMEOUT=1800 tests/docker/run tests/docker/check-phone
    DOCKER_STAGE=alpine DOCKER_TIMEOUT=2400 tests/docker/run tests/docker/check-alpine

# Prepare the two libraries as if they were going to be published. It sends nothing.
library-test:
    DOCKER_STAGE=publish tests/docker/run tests/docker/check-libraries
