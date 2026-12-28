# ubuntu_base

This package pins the Ubuntu 24.04.5 arm64 base rootfs in `pin.json`. The
swift.org Linux toolchain binaries need glibc 2.39 and libraries newer than the
build host provides, so `rules/objc_darwin.bzl` runs them through this rootfs's
dynamic loader and library directory via `//tools/darwin_launcher`.

Targets:

- `//third_party/ubuntu_base:loader` (`usr/lib/aarch64-linux-gnu/ld-linux-aarch64.so.1`)
- `//third_party/ubuntu_base:runtime_libs` (`usr/lib/aarch64-linux-gnu/**`)

Archive: https://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/ubuntu-base-24.04.5-base-arm64.tar.gz

SHA-256: `a91d5a93010193712d346d761372b7c9db6dfcf093893161c64ca107f05914f2`

## Updating the pin

Update `version`, `upstream`, `sha256`, and `asset` together in `pin.json`,
then update `NOTICE`.
