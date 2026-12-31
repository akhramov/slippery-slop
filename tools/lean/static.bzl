"""Static linking for rules_lean4, whose `lean_binary` uses Lean's own compiler, which cannot do that.

A `cc_binary` with `lean_c` as its `srcs` and `//tools/lean:runtime` in its `deps` is built by the
system's C compiler instead.
"""

load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_lean4//lean:defs.bzl", "LeanInfo")
load("@rules_lean4//lean:toolchain.bzl", "TOOLCHAIN_TYPE")

_LeanCInfo = provider("The generated C of a module and all it imports.", fields = ["files"])

def _collect_c_impl(target, ctx):
    imports = [d[_LeanCInfo].files for d in ctx.rule.attr.deps if _LeanCInfo in d]
    return [_LeanCInfo(files = depset([target[LeanInfo].c], transitive = imports))]

_collect_c = aspect(
    implementation = _collect_c_impl,
    attr_aspects = ["deps"],
    required_providers = [LeanInfo],
)

lean_c = rule(
    doc = "The generated C of a module and everything it imports.",
    implementation = lambda ctx: [DefaultInfo(files = ctx.attr.module[_LeanCInfo].files)],
    attrs = {"module": attr.label(providers = [LeanInfo], aspects = [_collect_c], mandatory = True)},
)

# In the order the linker is given them. They refer to each other in circles.
_LIBS = [
    "lib/lean/" + lib
    for lib in ["libleancpp.a", "libInit.a", "libStd.a", "libleanrt.a", "libLean.a", "libcadical.a"]
] + [
    "lib/" + lib
    for lib in ["libc++.a", "libc++abi.a", "libgmp.a", "libuv.a", "libssl.a", "libcrypto.a"]
]

def _lean_runtime_impl(ctx):
    lean = ctx.toolchains[TOOLCHAIN_TYPE].lean
    root = lean.lean.path.removesuffix("bin/lean")
    files = {f.path.removeprefix(root): f for f in lean.cc_files.to_list()}
    libs = [files[lib] for lib in _LIBS]
    linker_input = cc_common.create_linker_input(
        owner = ctx.label,
        user_link_flags = depset(["-Wl,--start-group"] + [f.path for f in libs] + ["-lgcc_eh", "-lc", "-lm", "-Wl,--end-group"]),
        additional_inputs = depset(libs),
    )
    return [CcInfo(
        compilation_context = cc_common.create_compilation_context(
            headers = depset([f for path, f in files.items() if path.startswith("include/")]),
            system_includes = depset([root + "include"]),
        ),
        linking_context = cc_common.create_linking_context(linker_inputs = depset([linker_input])),
    )]

lean_runtime = rule(
    doc = "The headers and static libraries that compiled Lean code needs, from the Lean toolchain.",
    implementation = _lean_runtime_impl,
    toolchains = [TOOLCHAIN_TYPE],
    provides = [CcInfo],
)
