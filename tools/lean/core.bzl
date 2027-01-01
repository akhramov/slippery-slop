"""Lean programs for processors that Lean is not released for.

Lean compiles to C that suits all of them, but its own library comes as machine code. So the C of that
library is made again here, and compiled with the runtime from Lean's source.
"""

load("@rules_lean4//lean:toolchain.bzl", "TOOLCHAIN_TYPE")
load("@rules_pkg//pkg:providers.bzl", "PackageFilesInfo")

def _lean_core_c_impl(ctx):
    lean = ctx.toolchains[TOOLCHAIN_TYPE].lean
    library = [
        f
        for f in lean.files.to_list()
        if f.extension != "ilean" and "/lib/lean/" in f.path or ".so" in f.basename
    ]
    outs = []
    for src in ctx.files.srcs:
        name = src.path.partition("/src/")[2]
        out = ctx.actions.declare_file("{}/{}.c".format(ctx.label.name, name.removesuffix(".lean")))
        outs.append(out)
        ctx.actions.run_shell(
            inputs = [src] + library,
            outputs = [out],
            tools = [lean.lean],
            # Lean would follow a link, and then not know the module's name from its path.
            command = 'top=$PWD; mkdir -p "src/$(dirname "$4")" && cp -L "$1" "src/$4" && cd src && exec "$top/$2" -R . -c "$top/$3" "$4"',
            arguments = [src.path, lean.lean.path, out.path, name],
            mnemonic = "LeanCoreC",
            progress_message = "Translating Lean's %s to C" % name,
        )
    return [DefaultInfo(files = depset(outs))]

lean_core_c = rule(
    doc = "The C of modules of Lean's own library, from their sources.",
    implementation = _lean_core_c_impl,
    attrs = {"srcs": attr.label_list(allow_files = [".lean"], mandatory = True)},
    toolchains = [TOOLCHAIN_TYPE],
)

def _lean_modules_impl(ctx):
    files = {}
    for f in ctx.toolchains[TOOLCHAIN_TYPE].lean.files.to_list():
        name = f.path.partition("/lib/lean/")[2]
        if name.endswith((".olean", ".ir", ".ir.sig")) and name.startswith(tuple(ctx.attr.prefixes)):
            files[name] = f
    return [
        DefaultInfo(files = depset(files.values())),
        PackageFilesInfo(dest_src_map = files, attributes = {}),
    ]

lean_modules = rule(
    doc = "The public half of modules of Lean's own library, for rules_pkg.",
    implementation = _lean_modules_impl,
    attrs = {"prefixes": attr.string_list(mandatory = True, doc = "What their files' names start with.")},
    toolchains = [TOOLCHAIN_TYPE],
)

def _to_platform_impl(_settings, attr):
    return {"//command_line_option:platforms": str(attr.platform)}

_to_platform = transition(
    implementation = _to_platform_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms"],
)

def _for_platform_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.symlink(output = out, target_file = ctx.executable.program, is_executable = True)
    return [DefaultInfo(files = depset([out]))]

for_platform = rule(
    doc = "A program, built for another platform than the one that the build is for.",
    implementation = _for_platform_impl,
    attrs = {
        "platform": attr.label(mandatory = True),
        "program": attr.label(mandatory = True, executable = True, cfg = _to_platform),
    },
)
