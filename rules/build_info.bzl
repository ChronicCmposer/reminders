def _build_info_impl(ctx):
    out = ctx.actions.declare_file(ctx.attr.out)
    arguments = [
        ctx.info_file.path,
        ctx.version_file.path,
        out.path,
    ]
    ctx.actions.run(
        executable = ctx.executable._writer,
        arguments = arguments,
        inputs = [
            ctx.info_file,
            ctx.version_file,
        ],
        outputs = [out],
        mnemonic = "BuildInfo",
        progress_message = "Generating %s" % out.path,
    )
    return [DefaultInfo(files = depset([out]))]

build_info = rule(
    implementation = _build_info_impl,
    attrs = {
        "out": attr.string(mandatory = True),
        "_writer": attr.label(
            default = Label("//tools/build_info:build_info_writer"),
            executable = True,
            cfg = "exec",
        ),
    },
)
