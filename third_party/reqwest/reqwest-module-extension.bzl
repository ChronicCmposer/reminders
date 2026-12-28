_PIN = Label("//third_party/reqwest:pin.json")
_HEX_DIGITS = "0123456789abcdef"

def _require(pin, field):
    value = pin.get(field)
    if value == None or value == "":
        fail("third_party/reqwest/pin.json: missing required field %r" % field)
    if type(value) != "string":
        fail("third_party/reqwest/pin.json: field %r must be a string" % field)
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
        fail("third_party/reqwest/pin.json: source_only must be a boolean")
    if not source_only:
        fail("third_party/reqwest/pin.json: reqwest is a source-only pin")
    if "binary" in pin:
        fail("third_party/reqwest/pin.json: source_only pins must not set 'binary'")

    if not pin["upstream"].startswith("https://"):
        fail("third_party/reqwest/pin.json: upstream %r is not https" % pin["upstream"])

    sha256 = pin["sha256"]
    if len(sha256) != 64:
        fail("third_party/reqwest/pin.json: sha256 %r is not 64 hex digits" % sha256)
    if not _is_lower_hex(sha256):
        fail("third_party/reqwest/pin.json: sha256 %r is not lowercase hex" % sha256)

    upstream_basename = pin["upstream"].split("#")[0].split("?")[0].split("/")[-1]
    if pin["asset"] != upstream_basename:
        fail("third_party/reqwest/pin.json: asset %r does not match upstream basename %r" % (pin["asset"], upstream_basename))

    if "strip_prefix" not in pin:
        fail("third_party/reqwest/pin.json: missing required field 'strip_prefix'")
    strip_prefix = pin["strip_prefix"]
    if type(strip_prefix) != "string" or strip_prefix == "":
        fail("third_party/reqwest/pin.json: strip_prefix must be a non-empty string")
    if strip_prefix.startswith("/") or "\\" in strip_prefix:
        fail("third_party/reqwest/pin.json: strip_prefix %r must be a relative POSIX path" % strip_prefix)
    for part in strip_prefix.split("/"):
        if part == "..":
            fail("third_party/reqwest/pin.json: strip_prefix %r must not contain '..'" % strip_prefix)

    return pin

def _render_build_file(version):
    return """load("@rules_rs//rs:rust_library.bzl", "rust_library")

package(default_visibility = ["//visibility:public"])

rust_library(
    name = "reqwest",
    srcs = glob(["src/**/*.rs"]),
    crate_features = [
        "__rustls",
        "__tls",
        "charset",
        "form",
        "http2",
        "json",
        "query",
        "rustls-no-provider",
        "stream",
    ],
    crate_name = "reqwest",
    crate_root = "src/lib.rs",
    edition = "2021",
    rustc_flags = [
        "--check-cfg=cfg(test)",
        "--check-cfg=cfg(docsrs)",
        "--check-cfg=cfg(reqwest_unstable)",
        '--check-cfg=cfg(feature, values("__native-tls","__native-tls-alpn","__rustls","__rustls-aws-lc-rs","__tls","blocking","brotli","charset","cookie_crate","cookie_store","cookies","default","default-tls","deflate","encoding_rs","form","futures-channel","futures-util","gzip","h2","h3","h3-quinn","hickory-dns","hickory-resolver","http2","http3","hyper-rustls","hyper-tls","json","mime","mime_guess","multipart","native-tls","native-tls-crate","native-tls-no-alpn","native-tls-vendored","native-tls-vendored-no-alpn","once_cell","query","quinn","rustls","rustls-no-provider","rustls-pki-types","rustls-platform-verifier","serde","serde_json","serde_urlencoded","socks","stream","system-proxy","tokio-native-tls","tokio-rustls","tokio-util","wasm-streams","zstd"))',
    ],
    version = "%s",
    deps = [
        "@base64_022//:base64",
        "@bytes//:bytes",
        "@encoding_rs//:encoding_rs",
        "@futures_core//:futures_core",
        "@futures_util//:futures_util",
        "@h2//:h2",
        "@http//:http",
        "@http_body//:http_body",
        "@http_body_util//:http_body_util",
        "@hyper//:hyper",
        "@hyper_rustls//:hyper_rustls",
        "@hyper_util//:hyper_util",
        "@log//:log",
        "@mime//:mime",
        "@percent_encoding//:percent_encoding",
        "@pin_project_lite//:pin_project_lite",
        "@rustls//:rustls",
        "@rustls_pki_types//:rustls_pki_types",
        "@rustls_platform_verifier//:rustls_platform_verifier",
        "@serde//:serde",
        "@serde_json//:serde_json",
        "@serde_urlencoded//:serde_urlencoded",
        "@sync_wrapper//:sync_wrapper",
        "@tokio//:tokio",
        "@tokio_rustls//:tokio_rustls",
        "@tokio_util//:tokio_util",
        "@tower//:tower",
        "@tower_http//:tower_http",
        "@tower_service//:tower_service",
        "@url//:url",
    ],
)
""" % (version,)

def _reqwest_archive_impl(ctx):
    pin = _parse_pin(ctx)

    ctx.download_and_extract(
        url = pin["upstream"],
        sha256 = pin["sha256"],
        stripPrefix = pin["strip_prefix"],
        type = "tar.gz",
    )
    ctx.file("BUILD.bazel", _render_build_file(pin["version"]))
_reqwest_archive = repository_rule(
    implementation = _reqwest_archive_impl,
    attrs = {
        "pin": attr.label(
            default = _PIN,
            allow_single_file = True,
        ),
    },
)

def _reqwest_impl(module_ctx):
    for mod in module_ctx.modules:
        for tag in mod.tags.archive:
            _reqwest_archive(
                name = tag.name,
                pin = tag.pin,
            )

reqwest = module_extension(
    implementation = _reqwest_impl,
    tag_classes = {
        "archive": tag_class(
            attrs = {
                "name": attr.string(mandatory = True),
                "pin": attr.label(default = _PIN, allow_single_file = True),
            },
        ),
    },
)
