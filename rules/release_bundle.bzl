def _deploy_transition_impl(settings, attr):
    return {
        "linux": {
            "//command_line_option:platforms": "//platforms:linux_aarch64",
            "//command_line_option:platform_suffix": settings["//command_line_option:platform_suffix"],
        },
        "macos": {
            "//command_line_option:platforms": "//platforms:macos_arm64",
            "//command_line_option:platform_suffix": "macos",
        },
    }

_deploy_transition = transition(
    implementation = _deploy_transition_impl,
    inputs = ["//command_line_option:platform_suffix"],
    outputs = [
        "//command_line_option:platforms",
        "//command_line_option:platform_suffix",
    ],
)

def _mac_transition_impl(settings, attr):
    return {
        "//command_line_option:platforms": "//platforms:macos_arm64",
        "//command_line_option:platform_suffix": "macos",
    }

_mac_transition = transition(
    implementation = _mac_transition_impl,
    inputs = [],
    outputs = [
        "//command_line_option:platforms",
        "//command_line_option:platform_suffix",
    ],
)

def _linux_transition_impl(settings, attr):
    return {
        "//command_line_option:platforms": "//platforms:linux_aarch64",
        "//command_line_option:platform_suffix": settings["//command_line_option:platform_suffix"],
    }

_linux_transition = transition(
    implementation = _linux_transition_impl,
    inputs = ["//command_line_option:platform_suffix"],
    outputs = [
        "//command_line_option:platforms",
        "//command_line_option:platform_suffix",
    ],
)

def _single_file(target, description):
    files = target[DefaultInfo].files.to_list()
    if len(files) != 1:
        fail("release_bundle expected one file for %s, found %d" % (description, len(files)))
    return files[0]

def _release_bundle_impl(ctx):
    deploy_linux = _single_file(ctx.split_attr.deploy["linux"], "deploy linux")
    deploy_macos = _single_file(ctx.split_attr.deploy["macos"], "deploy macos")
    mac_bridge = _single_file(ctx.attr.mac_bridge[0], "mac bridge")
    mac_dylib = _single_file(ctx.attr.mac_dylib[0], "mac dylib")
    linux_mcp = _single_file(ctx.attr.linux_mcp[0], "linux mcp")

    out = ctx.actions.declare_directory(ctx.label.name)
    args = ctx.actions.args()
    args.add("assemble")
    args.add(out.path)
    args.add(ctx.file.build_info.path)

    entries = [
        ("deploy-linux-arm64", deploy_linux, "0755"),
        ("deploy-darwin-arm64", deploy_macos, "0755"),
        ("mac/RemindersBridge.app/Contents/Info.plist", ctx.file.mac_info_plist, "0644"),
        ("mac/RemindersBridge.app/Contents/MacOS/reminders-bridge", mac_bridge, "0755"),
        ("mac/RemindersBridge.app/Contents/Frameworks/libreminders_ffi_dylib.dylib", mac_dylib, "0755"),
        ("mac/config.json", ctx.file.mac_config, "0644"),
        ("mac/cc.cmposer.reminders-bridge.plist", ctx.file.mac_launch_agent, "0644"),
        ("linux/bin/reminders-mcp", linux_mcp, "0755"),
        ("linux/plugin/reminders-bridge/index.ts", ctx.file.plugin, "0644"),
    ]
    for destination, file, mode in entries:
        args.add(destination)
        args.add(file.path)
        args.add(mode)

    inputs = [
        ctx.file.build_info,
        ctx.file.mac_info_plist,
        ctx.file.mac_config,
        ctx.file.mac_launch_agent,
        ctx.file.plugin,
        deploy_linux,
        deploy_macos,
        mac_bridge,
        mac_dylib,
        linux_mcp,
    ]
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = [args],
        inputs = depset(inputs),
        outputs = [out],
        mnemonic = "ReleaseBundle",
        progress_message = "Assembling release bundle %s" % ctx.label.name,
    )
    return [DefaultInfo(files = depset([out]))]

release_bundle = rule(
    implementation = _release_bundle_impl,
    attrs = {
        "build_info": attr.label(
            allow_single_file = True,
            mandatory = True,
        ),
        "deploy": attr.label(
            cfg = _deploy_transition,
            mandatory = True,
        ),
        "linux_mcp": attr.label(
            cfg = _linux_transition,
            mandatory = True,
        ),
        "mac_bridge": attr.label(
            cfg = _mac_transition,
            mandatory = True,
        ),
        "mac_config": attr.label(
            allow_single_file = True,
            mandatory = True,
        ),
        "mac_dylib": attr.label(
            cfg = _mac_transition,
            mandatory = True,
        ),
        "mac_info_plist": attr.label(
            allow_single_file = True,
            mandatory = True,
        ),
        "mac_launch_agent": attr.label(
            allow_single_file = True,
            mandatory = True,
        ),
        "plugin": attr.label(
            allow_single_file = True,
            mandatory = True,
        ),
        "_allowlist_function_transition": attr.label(
            default = Label("@bazel_tools//tools/allowlists/function_transition_allowlist"),
        ),
        "_tool": attr.label(
            default = Label("//tools/release_bundle:release_bundle_tool"),
            executable = True,
            cfg = "exec",
        ),
    },
)
