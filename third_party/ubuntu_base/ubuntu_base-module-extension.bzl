_PIN = Label("//third_party/ubuntu_base:pin.json")
_HEX_DIGITS = "0123456789abcdef"

def _require_string(pin, field):
    value = pin.get(field)
    if value == None:
        fail("third_party/ubuntu_base/pin.json: missing required field %r" % field)
    if type(value) != "string":
        fail("third_party/ubuntu_base/pin.json: field %r must be a string" % field)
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
    for field in ["name", "version", "upstream", "sha256", "owner_repo", "asset", "strip_prefix"]:
        _require_string(pin, field)
    if not pin["upstream"].startswith("https://"):
        fail("third_party/ubuntu_base/pin.json: upstream %r is not https" % pin["upstream"])
    digest = pin["sha256"]
    if len(digest) != 64 or not _is_lower_hex(digest):
        fail("third_party/ubuntu_base/pin.json: sha256 %r is not 64 lowercase hex digits" % digest)
    basename = pin["upstream"].split("#")[0].split("?")[0].split("/")[-1]
    if pin["asset"] != basename:
        fail("third_party/ubuntu_base/pin.json: asset %r does not match upstream basename %r" % (pin["asset"], basename))
    strip_prefix = pin["strip_prefix"]
    if strip_prefix != "":
        if strip_prefix.startswith("/") or "\\" in strip_prefix:
            fail("third_party/ubuntu_base/pin.json: strip_prefix %r must be a relative POSIX path" % strip_prefix)
        for part in strip_prefix.split("/"):
            if part == "" or part == "." or part == "..":
                fail("third_party/ubuntu_base/pin.json: strip_prefix %r has an invalid path component" % strip_prefix)
    return pin

def _render_build():
    return """package(default_visibility = ["//visibility:public"])

filegroup(
    name = "loader",
    srcs = ["usr/lib/aarch64-linux-gnu/ld-linux-aarch64.so.1"],
)

filegroup(
    name = "runtime_libs",
    srcs = glob(["usr/lib/aarch64-linux-gnu/**"]),
)
"""

def _archive_impl(ctx):
    pin = _parse_pin(ctx)
    if pin["strip_prefix"] == "":
        ctx.download_and_extract(
            url = pin["upstream"],
            sha256 = pin["sha256"],
        )
    else:
        ctx.download_and_extract(
            url = pin["upstream"],
            sha256 = pin["sha256"],
            stripPrefix = pin["strip_prefix"],
        )
    ctx.file("BUILD.bazel", _render_build())

_ubuntu_base_archive = repository_rule(
    implementation = _archive_impl,
    attrs = {
        "pin": attr.label(
            default = _PIN,
            allow_single_file = True,
        ),
    },
)

def _ubuntu_base_impl(module_ctx):
    for mod in module_ctx.modules:
        for tag in mod.tags.archive:
            _ubuntu_base_archive(
                name = tag.name,
                pin = tag.pin,
            )
    return module_ctx.extension_metadata(reproducible = True)

ubuntu_base = module_extension(
    implementation = _ubuntu_base_impl,
    tag_classes = {
        "archive": tag_class(
            attrs = {
                "name": attr.string(mandatory = True),
                "pin": attr.label(default = _PIN, allow_single_file = True),
            },
        ),
    },
)
