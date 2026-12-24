# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: GPL-3.0-or-later

# Base image and packages are pinned to the same day. To update, change both the
# digest and the snapshot date.
FROM archlinux:base@sha256:ff915a70e9b20e35d4bd0b596df4d5955ad252c3df03b9fcc8f71890ea5ae334 AS test

RUN echo 'Server=https://archive.archlinux.org/repos/2026/12/22/$repo/os/$arch' \
        > /etc/pacman.d/mirrorlist \
    && pacman -Syu --noconfirm --needed dbus gcc pkgconf polkit rust socat \
    && pacman -Scc --noconfirm

# Its demo driver gives signals without an analyzer.
RUN pacman -S --noconfirm --needed sigrok-cli && pacman -Scc --noconfirm

# Named volumes copy these permissions, so any user can build in them.
RUN mkdir -m 1777 /target /cargo
ENV CARGO_HOME=/cargo CARGO_TARGET_DIR=/target HOME=/tmp INTERPRES_TEST_CONTAINER=1
WORKDIR /src

# Everything `just check` needs, Glossa included.
FROM test AS check
# Weston shows the windows of its tests, which also need every language.
RUN pacman -S --noconfirm --needed blueprint-compiler cargo-audit cargo-deny gettext git \
        glibc-locales gtk4 just libadwaita reuse weston \
    && pacman -Scc --noconfirm
