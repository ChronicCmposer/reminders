def _materialize_executable_impl(ctx):
    src = ctx.file.src
    out = ctx.outputs.executable
    ctx.actions.symlink(
        output = out,
        target_file = src,
        is_executable = True,
    )
    return [DefaultInfo(files = depset([out]), executable = out)]

materialize_executable = rule(
    implementation = _materialize_executable_impl,
    executable = True,
    attrs = {
        "src": attr.label(
            allow_single_file = True,
            mandatory = True,
            cfg = "exec",
        ),
    },
)

def _unsupported_platform_impl(ctx):
    fail("third_party/workspace_tools: no pinned workspace-tools archive matches this platform; add a pin for the requested architecture.")

unsupported_platform = rule(
    implementation = _unsupported_platform_impl,
)
