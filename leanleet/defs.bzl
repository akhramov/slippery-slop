"""Solutions of LeetCode problems in Lean, as C that LeetCode takes."""

load("@rules_cc//cc:cc_test.bzl", "cc_test")
load("@rules_cc//cc:find_cc_toolchain.bzl", "CC_TOOLCHAIN_ATTRS", "find_cc_toolchain", "use_cc_toolchain")
load("@rules_lean4//lean:toolchain.bzl", "TOOLCHAIN_TYPE")

# The names of these stay in the preprocessed runtime, as LeetCode has its own.
_C_HEADERS = [
    "float",
    "limits",
    "math",
    "stdatomic",
    "stdbool",
    "stddef",
    "stdint",
    "stdio",
    "stdlib",
    "stdnoreturn",
    "string",
]

def _preprocessed_runtime_impl(ctx):
    cc = find_cc_toolchain(ctx)
    lean = ctx.toolchains[TOOLCHAIN_TYPE].lean
    lean_h = [f for f in lean.cc_files.to_list() if f.path.endswith("/include/lean/lean.h")][0]

    def header(path, content):
        out = ctx.actions.declare_file("{}/{}".format(ctx.label.name, path))
        ctx.actions.write(out, content)
        return out

    empty = [header(h + ".h", "") for h in _C_HEADERS]
    own = [
        # Without mimalloc, which is not on LeetCode.
        header("lean/config.h", "#pragma once\n#define LEAN_IS_STAGE0 0\n"),
        header("lean/version.h", "#pragma once\n"),
    ]
    out = ctx.actions.declare_file(ctx.label.name + ".c")
    args = ctx.actions.args()
    args.add_all(["-E", "-P", "-x", "c", "-std=gnu11", "-nostdinc", "-DNDEBUG"])

    # What lean.h asks of the headers that are left out.
    args.add_all([
        "-DFLT_EVAL_METHOD=0",
        "-DUINTPTR_MAX=__UINTPTR_MAX__",
        "-DUINT32_MAX=__UINT32_MAX__",
    ])
    args.add(empty[0].dirname, format = "-I%s")
    args.add(lean_h.dirname.removesuffix("/lean"), format = "-I%s")
    args.add(ctx.file.src)
    args.add("-o", out)
    ctx.actions.run(
        executable = cc.compiler_executable,
        arguments = [args],
        inputs = depset([ctx.file.src, lean_h] + empty + own, transitive = [cc.all_files]),
        outputs = [out],
        mnemonic = "LeanleetRuntime",
    )
    return [DefaultInfo(files = depset([out]))]

preprocessed_runtime = rule(
    doc = "`runtime.c` and `lean.h`, without macros and with the names of C's own headers left as they are.",
    implementation = _preprocessed_runtime_impl,
    attrs = {"src": attr.label(allow_single_file = [".c"], mandatory = True)} | CC_TOOLCHAIN_ATTRS,
    toolchains = use_cc_toolchain() + [TOOLCHAIN_TYPE],
)

def _leanleet_library_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".bin")
    args = ctx.actions.args()
    args.add("library")
    args.add(out)
    args.add_all(ctx.files.srcs)
    ctx.actions.run(
        executable = ctx.executable._leanleet,
        arguments = [args],
        inputs = ctx.files.srcs,
        outputs = [out],
        mnemonic = "LeanleetLibrary",
    )
    return [DefaultInfo(files = depset([out]))]

def _lean_program_impl(ctx):
    lean = ctx.toolchains[TOOLCHAIN_TYPE].lean
    return [DefaultInfo(files = depset([lean.lean]), runfiles = ctx.runfiles(transitive_files = lean.files))]

lean_program = rule(
    doc = "The toolchain's `lean`.",
    implementation = _lean_program_impl,
    toolchains = [TOOLCHAIN_TYPE],
)

_LEANLEET = attr.label(default = "//leanleet", executable = True, cfg = "exec")

leanleet_library = rule(
    doc = "The C that solutions take what they use from. Files that come first are preferred.",
    implementation = _leanleet_library_impl,
    attrs = {
        "srcs": attr.label_list(allow_files = [".c"], mandatory = True),
        "_leanleet": _LEANLEET,
    },
)

def _leetcode_solution_impl(ctx):
    lean = ctx.toolchains[TOOLCHAIN_TYPE].lean
    out = ctx.actions.declare_file(ctx.label.name + ".c")
    args = ctx.actions.args()
    args.add("build")
    args.add("--lean", lean.lean)
    args.add("--library", ctx.file._library)
    args.add("--signature", ctx.attr.signature)
    args.add(ctx.file.src)
    args.add(out)
    ctx.actions.run(
        executable = ctx.executable._leanleet,
        arguments = [args],
        inputs = depset([ctx.file.src, ctx.file._library], transitive = [lean.files]),
        outputs = [out],
        tools = [lean.lean],
        mnemonic = "Leetcode",
        progress_message = "Making C of %{input}",
        toolchain = TOOLCHAIN_TYPE,
    )
    return [DefaultInfo(files = depset([out]))]

leetcode_solution = rule(
    doc = "`<name>.c`, to paste into LeetCode with C as the language.",
    implementation = _leetcode_solution_impl,
    attrs = {
        "signature": attr.string(mandatory = True, doc = "The function, as in the C that LeetCode starts with."),
        "src": attr.label(allow_single_file = [".lean"], mandatory = True),
        "_leanleet": _LEANLEET,
        "_library": attr.label(default = "//leanleet:library", allow_single_file = True),
    },
    toolchains = [TOOLCHAIN_TYPE],
)

def leetcode_test(name, solution, src, prelude = None, plain_malloc = False, **kwargs):
    """Runs a solution's C as LeetCode would: in one file, after the types that LeetCode defines.

    Args:
      name: the test.
      solution: the `leetcode_solution`.
      src: C with a `main`, which calls the solution with `judge.h`.
      prelude: C with the types and functions that LeetCode has for this problem only.
      plain_malloc: whether to allocate everything with malloc, which finds more mistakes.
      **kwargs: for the `cc_test`.
    """
    preludes = ["//leanleet:judge.h"] + ([prelude] if prelude else [])
    cc_test(
        name = name,
        size = "small",
        srcs = [src],
        copts = [
            "-std=gnu11",
            "-O2",
            "-w",
        ] + [
            flag
            for file in preludes + [solution]
            for flag in ("-include", "$(execpath {})".format(file))
        ],
        additional_compiler_inputs = preludes + [solution],
        linkopts = ["-lm"],
        local_defines = ["LEANLEET_PLAIN_MALLOC={}".format(int(plain_malloc))],
        **kwargs
    )
