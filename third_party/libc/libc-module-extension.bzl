_PIN = Label("//third_party/libc:pin.json")
_HEX_DIGITS = "0123456789abcdef"

def _require(pin, field):
    value = pin.get(field)
    if value == None or value == "":
        fail("third_party/libc/pin.json: missing required field %r" % field)
    if type(value) != "string":
        fail("third_party/libc/pin.json: field %r must be a string" % field)
    return value

def _is_lower_hex(value):
    if value == "":
        return False
    for ch in value.elems():
        if ch not in _HEX_DIGITS:
            return False
    return True

def _parse_pin(ctx):
    pin = json.decode(ctx.read(ctx.attr.pin))

    for field in ["name", "version", "upstream", "sha256", "owner_repo", "asset"]:
        _require(pin, field)

    source_only = pin.get("source_only", False)
    if type(source_only) != "bool":
        fail("third_party/libc/pin.json: source_only must be a boolean")
    if not source_only:
        fail("third_party/libc/pin.json: libc is a source-only pin")
    if "binary" in pin:
        fail("third_party/libc/pin.json: source_only pins must not set 'binary'")

    if not pin["upstream"].startswith("https://"):
        fail("third_party/libc/pin.json: upstream %r is not https" % pin["upstream"])

    sha256 = pin["sha256"]
    if len(sha256) != 64:
        fail("third_party/libc/pin.json: sha256 %r is not 64 hex digits" % sha256)
    if not _is_lower_hex(sha256):
        fail("third_party/libc/pin.json: sha256 %r is not lowercase hex" % sha256)

    upstream_basename = pin["upstream"].split("#")[0].split("?")[0].split("/")[-1]
    if pin["asset"] != upstream_basename:
        fail("third_party/libc/pin.json: asset %r does not match upstream basename %r" % (pin["asset"], upstream_basename))

    if "strip_prefix" not in pin:
        fail("third_party/libc/pin.json: missing required field 'strip_prefix'")
    strip_prefix = pin["strip_prefix"]
    if type(strip_prefix) != "string" or strip_prefix == "":
        fail("third_party/libc/pin.json: strip_prefix must be a non-empty string")
    if strip_prefix.startswith("/") or "\\" in strip_prefix:
        fail("third_party/libc/pin.json: strip_prefix %r must be a relative POSIX path" % strip_prefix)
    for part in strip_prefix.split("/"):
        if part == "..":
            fail("third_party/libc/pin.json: strip_prefix %r must not contain '..'" % strip_prefix)

    return pin

def _render_build_file(version):
    return """load("@rules_rs//rs:rust_library.bzl", "rust_library")

package(default_visibility = ["//visibility:public"])

rust_library(
    name = "libc",
    srcs = glob(["src/**/*.rs"]),
    crate_features = ["std", "extra_traits"],
    crate_name = "libc",
    crate_root = "src/lib.rs",
    edition = "2021",
    rustc_flags = [
        "--check-cfg=cfg(test)",
        "--check-cfg=cfg(emscripten_fsblkcnt_is_32bit)",
        "--check-cfg=cfg(emscripten_nfds_is_ulong)",
        "--check-cfg=cfg(emscripten_old_stat_abi)",
        "--check-cfg=cfg(emscripten_sigset_large)",
        "--check-cfg=cfg(espidf_picolibc)",
        "--check-cfg=cfg(espidf_time32)",
        "--check-cfg=cfg(freebsd10)",
        "--check-cfg=cfg(freebsd11)",
        "--check-cfg=cfg(freebsd12)",
        "--check-cfg=cfg(freebsd13)",
        "--check-cfg=cfg(freebsd14)",
        "--check-cfg=cfg(freebsd15)",
        "--check-cfg=cfg(gnu_file_offset_bits64)",
        "--check-cfg=cfg(gnu_time_bits64)",
        "--check-cfg=cfg(libc_deny_warnings)",
        "--check-cfg=cfg(libc_elfv2)",
        "--check-cfg=cfg(libc_pauthtest)",
        "--check-cfg=cfg(linux_time_bits64)",
        "--check-cfg=cfg(musl32_time64)",
        "--check-cfg=cfg(musl_redir_time64)",
        "--check-cfg=cfg(musl_v1_2)",
        "--check-cfg=cfg(uclibc32_time64)",
        "--check-cfg=cfg(vxworks_lt_25_09)",
        '--check-cfg=cfg(target_os,values("switch","aix","ohos","hurd","rtems","visionos","nuttx","cygwin","qurt","qnx","helenos","qtee"))',
        '--check-cfg=cfg(target_env,values("illumos","wasi","aix","ohos","nto71_iosock"))',
        '--check-cfg=cfg(target_arch,values("loongarch64","mips32r6","mips64r6","csky"))',
        '--check-cfg=cfg(feature,values("align","const-extern-fn","default","extra_traits","rustc-dep-of-std","std","use_std"))',
        "--cfg",
        "linux_time_bits64",
    ],
    version = "%s",
)
""" % (version,)

def _libc_archive_impl(ctx):
    pin = _parse_pin(ctx)

    ctx.download_and_extract(
        url = pin["upstream"],
        sha256 = pin["sha256"],
        stripPrefix = pin["strip_prefix"],
        type = "tar.gz",
    )
    ctx.file("BUILD.bazel", _render_build_file(pin["version"]))
_libc_archive = repository_rule(
    implementation = _libc_archive_impl,
    attrs = {
        "pin": attr.label(
            default = _PIN,
            allow_single_file = True,
        ),
    },
)

def _libc_impl(module_ctx):
    for mod in module_ctx.modules:
        for tag in mod.tags.archive:
            _libc_archive(
                name = tag.name,
                pin = tag.pin,
            )

libc = module_extension(
    implementation = _libc_impl,
    tag_classes = {
        "archive": tag_class(
            attrs = {
                "name": attr.string(mandatory = True),
                "pin": attr.label(default = _PIN, allow_single_file = True),
            },
        ),
    },
)
