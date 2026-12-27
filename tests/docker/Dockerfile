# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: MIT OR Apache-2.0

# Base image and packages are pinned to the same day. To update, change both the
# digest and the snapshot date.
FROM archlinux:base@sha256:ff915a70e9b20e35d4bd0b596df4d5955ad252c3df03b9fcc8f71890ea5ae334 AS test

RUN echo 'Server=https://archive.archlinux.org/repos/2026/12/22/$repo/os/$arch' \
        > /etc/pacman.d/mirrorlist \
    && pacman -Syu --noconfirm --needed dbus gcc pkgconf polkit rust socat \
    && pacman -Scc --noconfirm

# The demo driver of sigrok gives signals without an analyzer. rtl_433 reads recorded
# signals without a receiver.
RUN pacman -S --noconfirm --needed rtl_433 sigrok-cli && pacman -Scc --noconfirm

# Named volumes copy these permissions, so any user can build in them.
RUN mkdir -m 1777 /target /cargo
ENV CARGO_HOME=/cargo CARGO_TARGET_DIR=/target HOME=/tmp INTERPRES_TEST_CONTAINER=1
WORKDIR /src

# Programs of other projects that only the VM uses, and Arch does not package. They are
# GPL, run as separate programs, and nothing of ours contains them. The sum of BlueZ is
# also in the list that it signs.
FROM test AS vm-tools
RUN pacman -S --noconfirm --needed glib2-devel make && pacman -Scc --noconfirm
ADD --checksum=sha256:88b30feace372c4a61e6adb2534791c0cfba6123ebcca7f59bbb76580d4a6915 \
    https://github.com/linux-can/can-utils/archive/refs/tags/v2025.01.tar.gz /build/can-utils.tar.gz
ADD --checksum=sha256:6952c39eb5f8b0ee712cc50ab3bcff03be17c410dd97ca640f4849d9a1653ba3 \
    https://www.kernel.org/pub/linux/bluetooth/bluez-5.88.tar.xz /build/bluez.tar.xz
WORKDIR /build
RUN tar -xf can-utils.tar.gz && make -C can-utils-* canplayer \
    && install -D can-utils-*/canplayer /tools/canplayer
RUN tar -xf bluez.tar.xz && cd bluez-* \
    && ./configure --enable-testing --disable-systemd --disable-udev --disable-cups \
        --disable-obex --disable-client --disable-tools --disable-monitor --disable-manpages \
    && make -j2 emulator/btvirt && install -D emulator/btvirt /tools/btvirt

# For `tests/vm` in CI, with a kernel of its own. Without GTK, so the window of Glossa is
# only checked where it is compiled.
FROM test AS vm
RUN pacman -S --noconfirm --needed --assume-installed initramfs bluez bluez-utils cpio linux \
        openssh python-gobject qemu-system-x86 \
    && pacman -Scc --noconfirm
COPY --from=vm-tools /tools /usr/local/bin

# Everything `just check` needs, Glossa included.
FROM test AS check
# Weston shows the windows of its tests, which also need every language.
RUN pacman -S --noconfirm --needed blueprint-compiler cargo-audit cargo-deny gettext git \
        glibc-locales gtk4 just libadwaita reuse weston \
    && pacman -Scc --noconfirm

# Builds the Arch packages, for `packaging/arch/build`. It only has what the recipes ask
# for, so a dependency that they forget makes them fail.
FROM archlinux:base@sha256:ff915a70e9b20e35d4bd0b596df4d5955ad252c3df03b9fcc8f71890ea5ae334 AS package-tools
RUN echo 'Server=https://archive.archlinux.org/repos/2026/12/22/$repo/os/$arch' \
        > /etc/pacman.d/mirrorlist \
    && pacman -Syu --noconfirm --needed base-devel cargo cargo-auditable namcap python \
    && pacman -Scc --noconfirm
RUN useradd --create-home --uid 1000 builder && mkdir -m 1777 /cargo /build
ENV CARGO_HOME=/cargo
WORKDIR /build

FROM package-tools AS package
RUN pacman -S --noconfirm --needed blueprint-compiler gettext glib2-devel gtk4 libadwaita \
    && pacman -Scc --noconfirm

# Checks what `pc-906` will publish, and makes the manual.
FROM test AS publish
RUN pacman -S --noconfirm --needed cargo-semver-checks git mdbook python \
    && pacman -Scc --noconfirm

# Compiles for the phone: aarch64 with musl. QEMU runs what results, without any change
# in the kernel that all the containers share.
FROM test AS cross
RUN pacman -S --noconfirm --needed cargo-zigbuild file qemu-user-static rust-aarch64-musl zig \
    && pacman -Scc --noconfirm
ENV CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_RUNNER=qemu-aarch64-static ZIG_GLOBAL_CACHE_DIR=/cargo/zig

# What the phone has: musl, and the Rust, D-Bus and polkit of Alpine. Edge keeps no old
# packages, so only the base is pinned.
FROM alpine:edge@sha256:2dea97a48e36f00d50cb2bb9dda99384da355affd1e2041e85dcf20321d9cc83 AS alpine
RUN apk add --no-cache bash busctl cargo coreutils dbus gcc musl-dev pkgconf polkit python3 rust \
    socat tar tzdata util-linux-misc zstd
RUN mkdir -m 1777 /target /cargo
ENV CARGO_HOME=/cargo CARGO_TARGET_DIR=/target/alpine HOME=/tmp INTERPRES_TEST_CONTAINER=1
WORKDIR /src
