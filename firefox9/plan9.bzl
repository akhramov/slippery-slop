"""Programs for 9front."""

load("@rules_cc//cc:cc_binary.bzl", "cc_binary")

# No red zone, since the kernel delivers notes on the stack of whoever gets them.
COPTS = [
    "-O2",
    "-fno-pic",
    "-fno-pie",
    "-fno-stack-protector",
    "-mno-red-zone",
]

def _plan9_transition_impl(_settings, _attr):
    return {"//command_line_option:platforms": str(Label(":plan9_amd64"))}

_plan9_transition = transition(
    implementation = _plan9_transition_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms"],
)

def _for_plan9_impl(ctx):
    # Under a name in bazel-bin, which is not where the other platform's files are.
    out = ctx.actions.declare_directory(ctx.attr.out)
    ctx.actions.symlink(output = out, target_file = ctx.files.src[0])
    return [DefaultInfo(files = depset([out]), runfiles = ctx.runfiles([out]))]

for_plan9 = rule(
    implementation = _for_plan9_impl,
    attrs = {
        "out": attr.string(mandatory = True),
        "src": attr.label(cfg = _plan9_transition, mandatory = True),
    },
    doc = "The folder that a target makes, built for Plan 9 whatever the platform.",
)

def plan9_binary(name, srcs, copts = [], deps = []):
    """Links `name`.elf and turns it into the Plan 9 program `name`.

    Args:
        name: Name of the program.
        srcs: C, C++ and assembly.
        copts: More compiler options.
        deps: Libraries.
    """
    cc_binary(
        name = name + ".elf",
        srcs = srcs,
        additional_linker_inputs = [Label(":plan9.ld")],
        copts = COPTS + copts,
        linkopts = [
            "-nostdlib",
            "-static",
            "-Wl,-T,$(location {})".format(Label(":plan9.ld")),
            "-Wl,-z,norelro",
            "-Wl,--build-id=none",
        ],
        linkstatic = True,
        target_compatible_with = [Label(":plan9")],
        deps = deps,
    )
    native.genrule(
        name = name,
        srcs = [name + ".elf"],
        outs = [name + ".aout"],
        cmd = "$(execpath {}) $< $@".format(Label(":elf2aout")),
        target_compatible_with = [Label(":plan9")],
        tools = [Label(":elf2aout")],
    )
