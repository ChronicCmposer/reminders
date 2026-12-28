_PIN = Label("//third_party/swift_toolchain:pin.json")
_HEX_DIGITS = "0123456789abcdef"

def _require_string(pin, field):
    value = pin.get(field)
    if value == None or value == "":
        fail("third_party/swift_toolchain/pin.json: missing required field %r" % field)
    if type(value) != "string":
        fail("third_party/swift_toolchain/pin.json: field %r must be a string" % field)
    return value

def _is_lower_hex(value):
    if value == "":
        return False
    for ch in value.elems():
        if ch not in _HEX_DIGITS:
            return False
    return True

def _validate_relative_path(field, value):
    if value.startswith("/") or "\\" in value:
        fail("third_party/swift_toolchain/pin.json: %s %r must be a relative POSIX path" % (field, value))
    for part in value.split("/"):
        if part == "" or part == "." or part == "..":
            fail("third_party/swift_toolchain/pin.json: %s %r has an invalid path component" % (field, value))

def _parse_pin(ctx):
    pin = json.decode(ctx.read(ctx.attr.pin))
    for field in ["name", "version", "upstream", "sha256", "owner_repo", "asset", "strip_prefix", "clang_resource_dir"]:
        _require_string(pin, field)
    if not pin["upstream"].startswith("https://"):
        fail("third_party/swift_toolchain/pin.json: upstream %r is not https" % pin["upstream"])
    digest = pin["sha256"]
    if len(digest) != 64 or not _is_lower_hex(digest):
        fail("third_party/swift_toolchain/pin.json: sha256 %r is not 64 lowercase hex digits" % digest)
    basename = pin["upstream"].split("#")[0].split("?")[0].split("/")[-1]
    if pin["asset"] != basename:
        fail("third_party/swift_toolchain/pin.json: asset %r does not match upstream basename %r" % (pin["asset"], basename))
    _validate_relative_path("strip_prefix", pin["strip_prefix"])
    _validate_relative_path("clang_resource_dir", pin["clang_resource_dir"])
    return pin

def _render_build(resource_dir):
    marker = resource_dir + "/resource.marker"
    return """package(default_visibility = ["//visibility:public"])

exports_files(["%s"])

filegroup(
    name = "clang",
    srcs = ["usr/bin/clang-21"],
)

filegroup(
    name = "llvm_objdump",
    srcs = ["usr/bin/llvm-objdump"],
)

filegroup(
    name = "clang_resources",
    srcs = glob(["usr/lib/clang/**"]),
)

filegroup(
    name = "clang_resource_marker",
    srcs = ["%s"],
)
""" % (marker, marker)

def _archive_impl(ctx):
    pin = _parse_pin(ctx)
    ctx.download_and_extract(
        url = pin["upstream"],
        sha256 = pin["sha256"],
        stripPrefix = pin["strip_prefix"],
    )
    marker = pin["clang_resource_dir"] + "/resource.marker"
    if not ctx.path(pin["clang_resource_dir"]).is_dir:
        fail("third_party/swift_toolchain: expected resource directory %r in archive" % pin["clang_resource_dir"])
    ctx.file(marker, "clang resource directory\n")
    ctx.file("BUILD.bazel", _render_build(pin["clang_resource_dir"]))

_swift_toolchain_archive = repository_rule(
    implementation = _archive_impl,
    attrs = {
        "pin": attr.label(
            default = _PIN,
            allow_single_file = True,
        ),
    },
)

def _swift_toolchain_impl(module_ctx):
    for mod in module_ctx.modules:
        for tag in mod.tags.archive:
            _swift_toolchain_archive(
                name = tag.name,
                pin = tag.pin,
            )
    return module_ctx.extension_metadata(reproducible = True)

swift_toolchain = module_extension(
    implementation = _swift_toolchain_impl,
    tag_classes = {
        "archive": tag_class(
            attrs = {
                "name": attr.string(mandatory = True),
                "pin": attr.label(default = _PIN, allow_single_file = True),
            },
        ),
    },
)
