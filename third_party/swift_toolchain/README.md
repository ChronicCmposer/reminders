# swift_toolchain

This package pins the swift.org Swift 6.4.4 Linux aarch64 toolchain archive in
`pin.json`. Bazel downloads the archive from the pinned URL, verifies `sha256`,
extracts it with Bazel-native extraction, and exposes the Objective-C
cross-compilation tools needed by `rules/objc_darwin.bzl`:

- `//third_party/swift_toolchain:clang` (`usr/bin/clang-21`)
- `//third_party/swift_toolchain:llvm_objdump` (`usr/bin/llvm-objdump`)
- `//third_party/swift_toolchain:clang_resources` (`usr/lib/clang/**`)
- `//third_party/swift_toolchain:clang_resource_marker` (marks the resource directory)

The tool binaries are run through the pinned Ubuntu 24.04 loader from
`//third_party/ubuntu_base`; the toolchain's own `ld64.lld` is not used.
Linking uses `@rules_rs`'s Rust 1.92.0 `rust-lld` (`ld64.lld`).

The archive contains no `llvm-libtool-darwin`; the ObjC dylib pipeline links
directly with `ld64.lld`, so no libtool is required.

Archive: https://download.swift.org/swift-6.4.4-release/ubuntu2404-aarch64/swift-6.4.4-RELEASE/swift-6.4.4-RELEASE-ubuntu24.04-aarch64.tar.gz

SHA-256: `7c3c966b31d94e26f526cf47d930b2915f7c1019e1090a84051b02eae689c211`

## Updating the pin

Update `version`, `upstream`, `sha256`, `asset`, `strip_prefix`, and
`clang_resource_dir` together in `pin.json`, then update `NOTICE`.
