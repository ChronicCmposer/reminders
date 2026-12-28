load("@rules_cc//cc:cc_library.bzl", "cc_library")

def ring_native():
    cc_library(
        name = "ring_core",
        srcs = [
            "crypto/curve25519/curve25519.c",
            "crypto/fipsmodule/aes/aes_nohw.c",
            "crypto/fipsmodule/bn/montgomery.c",
            "crypto/fipsmodule/bn/montgomery_inv.c",
            "crypto/fipsmodule/ec/ecp_nistz.c",
            "crypto/fipsmodule/ec/gfp_p256.c",
            "crypto/fipsmodule/ec/gfp_p384.c",
            "crypto/fipsmodule/ec/p256-nistz.c",
            "crypto/fipsmodule/ec/p256.c",
            "crypto/limbs/limbs.c",
            "crypto/mem.c",
            "crypto/poly1305/poly1305.c",
        ] + select({
            "@platforms//os:osx": native.glob(["pregenerated/*ios64.S"]),
            "//conditions:default": native.glob(["pregenerated/*linux64.S"]),
        }),
        hdrs = native.glob([
            "crypto/**/*.h",
            "crypto/**/*.inl",
            "include/**/*.h",
            "pregenerated/ring_core_generated/*.h",
            "third_party/fiat/*.h",
        ]),
        copts = select({
            "@platforms//os:osx": [
                "-fPIC",
                "-fvisibility=hidden",
                "-std=c1x",
            ],
            "//conditions:default": [
                "-fPIC",
                "-fvisibility=hidden",
                "-nostdlibinc",
                "-std=c1x",
            ],
        }),
        defines = select({
            "@platforms//os:osx": ["NDEBUG"],
            "//conditions:default": [
                "NDEBUG",
                "RING_CORE_NOSTDLIBINC=1",
            ],
        }),
        includes = [
            "include",
            "pregenerated",
        ],
        linkstatic = True,
    )
