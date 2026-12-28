DarwinSdkInfo = provider(fields = ["root"])

def _darwin_sdk_impl(ctx):
    image = ctx.file.image
    root_marker = ctx.file.root_marker
    pd_root = root_marker.dirname
    out = ctx.actions.declare_directory(ctx.label.name)
    args = ctx.actions.args()
    args.add("sdk")
    args.add("--image", image.path)
    args.add("--pd-root", pd_root)
    args.add("--out", out.path)
    inputs = depset([image, root_marker] + ctx.files.repo_files)
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = [args],
        inputs = inputs,
        outputs = [out],
        mnemonic = "DarwinSdk",
        progress_message = "Assembling Darwin SDK %s" % ctx.label.name,
    )
    return [
        DefaultInfo(files = depset([out])),
        DarwinSdkInfo(root = out),
    ]

darwin_sdk = rule(
    implementation = _darwin_sdk_impl,
    attrs = {
        "image": attr.label(
            allow_single_file = True,
            mandatory = True,
        ),
        "repo_files": attr.label(
            allow_files = True,
            mandatory = True,
        ),
        "root_marker": attr.label(
            allow_single_file = True,
            mandatory = True,
        ),
        "_tool": attr.label(
            default = Label("//tools/darwin_sdk:darwin_sdk"),
            executable = True,
            cfg = "exec",
        ),
    },
)

def _single_file(files, predicate, description):
    matches = []
    for file in files:
        if predicate(file.basename):
            matches.append(file)
    if len(matches) != 1:
        fail("expected exactly one %s, found %d" % (description, len(matches)))
    return matches[0]

def _objc_darwin_dylib_impl(ctx):
    sdk_root = ctx.attr.sdk[DarwinSdkInfo].root.path
    sdk_files = ctx.attr.sdk[DefaultInfo].files.to_list()
    loader = ctx.file._loader
    clang = ctx.file._clang
    resource_marker = ctx.file._clang_resource_marker
    resource_dir = resource_marker.dirname
    rust_lld = _single_file(ctx.files._rust_lld, lambda name: name == "rust-lld", "rust-lld")
    rust_lib_dirs = {}
    for file in ctx.files._rust_libs:
        if file.basename.startswith("libLLVM.so.21.1-") and "/rustlib/" not in file.dirname:
            rust_lib_dirs[file.dirname] = True
    if len(rust_lib_dirs) != 1:
        fail("expected exactly one rust LLVM library directory, found %d" % len(rust_lib_dirs))
    rust_lib_dir = rust_lib_dirs.keys()[0]
    compile_inputs = depset(
        [clang, loader, resource_marker] +
        ctx.files._clang_resources +
        ctx.files._ubuntu_libs +
        sdk_files +
        ctx.files.hdrs,
    )
    objects = []
    for source in ctx.files.srcs:
        if not source.basename.endswith(".m"):
            fail("objc_darwin_dylib only compiles .m sources: %s" % source.path)
        obj = ctx.actions.declare_file(ctx.label.name + "_" + source.basename + ".o")
        module_cache = ctx.actions.declare_directory(ctx.label.name + "_" + source.basename + ".cache")
        args = ctx.actions.args()
        args.add("--loader", loader.path)
        args.add("--")
        args.add(clang.path)
        args.add("-target", "arm64-apple-macos14.0")
        args.add("-isysroot", sdk_root)
        args.add("-resource-dir", resource_dir)
        args.add("-fobjc-arc")
        args.add("-fmodules")
        args.add("-DXNU_PLATFORM_MacOSX=1")
        args.add("-fmodules-cache-path=" + module_cache.path)
        args.add("-c", source.path)
        args.add("-o", obj.path)
        ctx.actions.run(
            executable = ctx.executable._launcher,
            arguments = [args],
            inputs = depset([source], transitive = [compile_inputs]),
            outputs = [obj, module_cache],
            mnemonic = "ObjcCompile",
            progress_message = "Compiling %s" % source.short_path,
        )
        objects.append(obj)
    out = ctx.outputs.out
    link_args = ctx.actions.args()
    link_args.add("--loader", loader.path)
    link_args.add("--lib", rust_lib_dir)
    link_args.add("--")
    link_args.add(rust_lld.path)
    link_args.add("-flavor", "darwin")
    link_args.add_all(["-platform_version", "macos", "14.0", "14.0"])
    link_args.add("-arch", "arm64")
    link_args.add("-dylib")
    link_args.add("-install_name", ctx.attr.install_name)
    link_args.add("-syslibroot", sdk_root)
    for framework in ctx.attr.frameworks:
        link_args.add("-framework", framework)
    for library in ctx.attr.libraries:
        link_args.add("-l" + library)
    link_args.add("-o", out.path)
    for obj in objects:
        link_args.add(obj.path)
    link_inputs = depset(
        objects +
        [loader, rust_lld] +
        ctx.files._rust_libs +
        ctx.files._ubuntu_libs +
        sdk_files,
    )
    ctx.actions.run(
        executable = ctx.executable._launcher,
        arguments = [link_args],
        inputs = link_inputs,
        outputs = [out],
        mnemonic = "ObjcLink",
        progress_message = "Linking %s" % out.short_path,
    )
    return [DefaultInfo(files = depset([out]))]

objc_darwin_dylib = rule(
    implementation = _objc_darwin_dylib_impl,
    attrs = {
        "srcs": attr.label_list(
            allow_files = [".m"],
            mandatory = True,
        ),
        "hdrs": attr.label_list(
            allow_files = [".h"],
        ),
        "sdk": attr.label(
            providers = [DarwinSdkInfo],
            mandatory = True,
        ),
        "frameworks": attr.string_list(),
        "libraries": attr.string_list(),
        "install_name": attr.string(mandatory = True),
        "_launcher": attr.label(
            default = Label("//tools/darwin_launcher:darwin_launcher"),
            executable = True,
            cfg = "exec",
        ),
        "_clang": attr.label(
            default = Label("//third_party/swift_toolchain:clang"),
            allow_single_file = True,
            cfg = "exec",
        ),
        "_clang_resources": attr.label(
            default = Label("//third_party/swift_toolchain:clang_resources"),
            allow_files = True,
            cfg = "exec",
        ),
        "_clang_resource_marker": attr.label(
            default = Label("//third_party/swift_toolchain:clang_resource_marker"),
            allow_single_file = True,
            cfg = "exec",
        ),
        "_loader": attr.label(
            default = Label("//third_party/ubuntu_base:loader"),
            allow_single_file = True,
            cfg = "exec",
        ),
        "_ubuntu_libs": attr.label(
            default = Label("//third_party/ubuntu_base:runtime_libs"),
            allow_files = True,
            cfg = "exec",
        ),
        "_rust_lld": attr.label(
            default = Label("//third_party:rust_lld"),
            allow_files = True,
            cfg = "exec",
        ),
        "_rust_libs": attr.label(
            default = Label("//third_party:rust_lld_libs"),
            allow_files = True,
            cfg = "exec",
        ),
    },
    outputs = {"out": "lib%{name}.dylib"},
)
