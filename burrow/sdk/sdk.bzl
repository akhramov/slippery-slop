"""The compilers and libraries for 9front in one folder, for build systems other than Bazel."""

load("@rules_cc//cc:action_names.bzl", "CPP_COMPILE_ACTION_NAME")
load("@rules_cc//cc:find_cc_toolchain.bzl", "find_cc_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")

# Names in the SDK, by what the folders and libraries of the toolchain end with.
_HEADERS = {
    "/libcxx_public_headers": "c++",
    "/libcxx_detail_headers": "c++detail",
    "/libcxxabi_headers_include_search_directory": "c++abi",
    "linux_kernel_headers_x86.6.16.12/include": "linux",
    "/musl_libc/generated/x86_64/includes": "musl",
    "+musl_libc/generated/x86_64/includes": "musl",
}

_TOOLS = ["clang", "lld", "llvm-ar", "llvm-nm", "llvm-objcopy"]

def _sdk_impl(ctx):
    out = ctx.actions.declare_directory(ctx.label.name)
    toolchain = find_cc_toolchain(ctx)
    features = cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = toolchain,
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features,
    )
    variables = cc_common.create_compile_variables(feature_configuration = features, cc_toolchain = toolchain)
    options = cc_common.get_memory_inefficient_command_line(
        feature_configuration = features,
        action_name = CPP_COMPILE_ACTION_NAME,
        variables = variables,
    )
    compiler = cc_common.get_tool_for_action(feature_configuration = features, action_name = CPP_COMPILE_ACTION_NAME)

    steps = ["set -eu", "mkdir -p $1/bin $1/include $1/lib"]
    found = {}
    for option, value in zip(options, options[1:]):
        if option == "-isystem":
            for end, name in _HEADERS.items():
                if value.endswith(end) and name not in found:
                    found[name] = True
                    steps.append("cp -rL {} $1/include/{}".format(value, name))
        if option.startswith("-resource-dir="):
            steps.append("cp -rL {} $1/lib/clang".format(option.removeprefix("-resource-dir=")))
    missing = [name for name in _HEADERS.values() if name not in found]
    if missing:
        fail("no headers for {} in {}".format(missing, options))

    libraries = []
    names = dict(ctx.attr.libraries)
    for linker_input in ctx.attr.libc[CcInfo].linking_context.linker_inputs.to_list():
        for library in linker_input.libraries:
            archive = library.static_library or library.pic_static_library
            for end, name in ctx.attr.libraries.items():
                if archive.basename == end:
                    names.pop(end, None)
                    libraries.append(archive)
                    steps.append("cp -L {} $1/lib/{}".format(archive.path, name))
    if names:
        fail("no libraries {} in {}".format(names.keys(), ctx.attr.libc.label))

    bin = compiler.rpartition("/")[0]
    steps += ["cp -L {}/{} $1/bin/".format(bin, tool) for tool in _TOOLS]
    steps += [
        "chmod -R u+w $1",
        "ln -s clang $1/bin/clang++",
        "ln -s lld $1/bin/ld.lld",
        "ln -s llvm-ar $1/bin/llvm-ranlib",
        "ln -s llvm-objcopy $1/bin/llvm-strip",
        # All of LLVM's tools are one program, which goes by its name.
        "for tool in objdump profdata readelf; do ln -s llvm-objcopy $1/bin/llvm-$tool; done",
        "cp -L {} $1/lib/plan9.ld".format(ctx.file._script.path),
        "cp -L {} $1/bin/elf2aout".format(ctx.executable._elf2aout.path),
        "cp -L {} $1/bin/plan9-cc".format(ctx.file._cc.path),
        "cp -L {} $1/bin/plan9-rustc".format(ctx.file._rustc.path),
        "chmod +x $1/bin/*",
        "ln -s plan9-cc $1/bin/plan9-c++",
        # All in libc.a, but asked for by name.
        "for l in dl m pthread resolv rt util; do $1/bin/llvm-ar rc $1/lib/lib$l.a; done",
    ]
    ctx.actions.run_shell(
        outputs = [out],
        inputs = depset(
            libraries + [ctx.file._script, ctx.file._cc, ctx.file._rustc],
            transitive = [toolchain.all_files],
        ),
        tools = [ctx.executable._elf2aout],
        arguments = [out.path],
        command = "\n".join(steps),
        mnemonic = "Sdk",
    )
    return [DefaultInfo(files = depset([out]))]

sdk = rule(
    implementation = _sdk_impl,
    attrs = {
        "libc": attr.label(mandatory = True, providers = [CcInfo]),
        "libraries": attr.string_dict(doc = "Names in the SDK by the names that Bazel gave them.", mandatory = True),
        "_cc": attr.label(default = "cc.sh", allow_single_file = True),
        "_elf2aout": attr.label(default = "//burrow:elf2aout", cfg = "exec", executable = True),
        "_rustc": attr.label(default = "rustc.sh", allow_single_file = True),
        "_script": attr.label(default = "//burrow:plan9.ld", allow_single_file = True),
    },
    fragments = ["cpp"],
    toolchains = use_cc_toolchain(),
)
