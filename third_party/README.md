# third_party

Pinned external artifacts live in their own package: `swift_toolchain`,
`ubuntu_base`, and `puredarwin`. Each has `pin.json` (URL + sha256),
`<dep>-module-extension.bzl`, `BUILD.bazel`, `README.md`, and `NOTICE`, and is
wired in `MODULE.bazel`.

The Rust 1.92.0 `rust-lld` used as `ld64.lld` comes from the registered
`rules_rs` toolchain and is exposed as `//third_party:rust_lld` and
`//third_party:rust_lld_libs`. These targets use the canonical repository label
`@@rules_rs++toolchains+rustc_linux_aarch64_1_92_0` because the `rules_rs`
toolchain extension does not export that repository through `use_repo`
metadata: importing it with `use_repo` triggers a direct-dependency warning and
is removed by `bazel mod tidy`. The canonical name is fixed by the pinned
`rules_rs` 0.2.5 module and Bazel 9.3.3 workspace.

Trade-off: canonical repository labels are an internal Bazel naming detail, so
upgrading `rules_rs` or Bazel may require updating the label; accepting that
coupling avoids an import that `bazel mod tidy` removes.
