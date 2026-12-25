# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: MIT OR Apache-2.0

# Builds and tests the Alpine packages. Edge keeps no old packages, so only the base is
# pinned. It is the same one as in tests/docker/Dockerfile.
FROM alpine:edge@sha256:2dea97a48e36f00d50cb2bb9dda99384da355affd1e2041e85dcf20321d9cc83 AS alpine-package-tools
RUN apk add --no-cache abuild atools-go bash build-base cargo cargo-auditable openssl python3
# The index only takes packages of a known key, and the test key is added at that moment.
RUN adduser -D -u 1000 builder && mkdir -m 1777 /cargo /build /key && chown builder /etc/apk/keys
ENV CARGO_HOME=/cargo
WORKDIR /build

FROM alpine-package-tools AS alpine-package
RUN apk add --no-cache blueprint-compiler gettext glib-dev gtk4.0-dev libadwaita-dev

# Compiles Glossa for the phone. The compiler is of this computer, and the libraries are of
# Alpine for aarch64, in their own directory. Only the result needs QEMU, without any
# change in the kernel of the computer. Rust of both processors has to be the same version.
FROM alpine-package AS glossa-arm
RUN apk add --no-cache clang file lld qemu-aarch64 weston weston-backend-headless weston-shell-desktop weston-clients \
        adwaita-icon-theme font-cantarell dbus dbus-x11
RUN mkdir -p /sysroot/etc/apk && cp -r /etc/apk/keys /etc/apk/repositories /sysroot/etc/apk \
    && cp /usr/share/apk/keys/aarch64/* /sysroot/etc/apk/keys \
    && apk add --root /sysroot --initdb --arch aarch64 --no-scripts --no-cache \
        gtk4.0-dev libadwaita-dev gcc musl-dev rust \
    && ln -s /sysroot/usr/lib/rustlib/aarch64-alpine-linux-musl /usr/lib/rustlib/

# A phone without a screen: Alpine with OpenRC, for the virtual machine of `tests/vm`.
# `check-alpine-packages` installs our packages there.
FROM alpine:edge@sha256:2dea97a48e36f00d50cb2bb9dda99384da355affd1e2041e85dcf20321d9cc83 AS alpine-system
RUN apk add --no-cache alpine-base bash bluez bluez-openrc coreutils dbus dbus-openrc eudev kmod \
        libcap-utils openrc polkit polkit-openrc procps-ng python3 setpriv shadow udev-init-scripts \
        udev-init-scripts-openrc util-linux-misc iproute2 \
    && for service in devfs dmesg udev udev-trigger udev-settle; do rc-update add "$service" sysinit; done \
    && for service in bootmisc syslog; do rc-update add "$service" boot; done \
    && for service in dbus polkit; do rc-update add "$service" default; done

FROM alpine:edge@sha256:2dea97a48e36f00d50cb2bb9dda99384da355affd1e2041e85dcf20321d9cc83 AS pack
RUN apk add --no-cache squashfs-tools
COPY --from=alpine-system / /system
RUN mksquashfs /system /system.squashfs -quiet -comp zstd -processors 1

FROM scratch AS alpine-disk
COPY --from=pack /system.squashfs /
