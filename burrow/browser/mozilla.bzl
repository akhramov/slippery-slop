"""Runs Mozilla's own build system for 9front."""

# It starts as many processes itself.
_JOBS = 6

def _resources(_os, _inputs):
    return {"cpu": _JOBS, "memory": 16000}

def _mozilla_build_impl(ctx):
    out = ctx.actions.declare_directory(ctx.label.name)
    sdk = ctx.files._sdk[0]
    args = ctx.actions.args()
    args.add_all([
        "OUT=" + out.path,
        "PROJECT=" + ctx.attr.project,
        "JOBS={}".format(_JOBS),
        "MOZCONFIG=" + ctx.file.mozconfig.path,
        "SOURCE=" + ctx.file._source.path,
        "SDK=" + sdk.path,
        "ELF2AOUT=" + ctx.executable._elf2aout.path,
        "CARGO=" + ctx.file._cargo.path,
        "RUST_STD=" + ctx.files._rust_std[0].dirname,
        "PYTHON=" + ctx.file._python.path,
        "TOOLS=" + ctx.files._tools[0].dirname,
        "LIBCLANG=" + ctx.files._libclang[0].dirname,
        "PATCHES=" + ctx.files._patches[0].dirname,
    ])
    args.add_joined(ctx.files._widget, join_with = " ", format_joined = "WIDGET=%s")
    args.add_joined(ctx.files.branding, join_with = " ", format_joined = "BRANDING=%s")
    args.add_joined(ctx.files.fonts, join_with = " ", format_joined = "FONTS=%s")
    ctx.actions.run_shell(
        outputs = [out],
        inputs = depset(
            [ctx.file.mozconfig, ctx.file._source, ctx.file._script, sdk] + ctx.files.branding + ctx.files.fonts +
            ctx.files._libclang + ctx.files._patches + ctx.files._python_files + ctx.files._rust +
            ctx.files._rust_std + ctx.files._tools + ctx.files._widget,
        ),
        tools = [ctx.executable._elf2aout],
        arguments = [ctx.file._script.path, args],
        command = 'script=$1; shift; exec env "$@" sh "$script"',
        # All that it needs has been fetched.
        execution_requirements = {"block-network": "1"},
        mnemonic = "Mozilla",
        progress_message = "Building %{label} with Mozilla's build system",
        resource_set = _resources,
        use_default_shell_env = True,
    )
    return [DefaultInfo(files = depset([out]))]

mozilla_build = rule(
    implementation = _mozilla_build_impl,
    doc = "A folder with a program for 9front from Firefox's source, and what it needs to run.",
    attrs = {
        "branding": attr.label_list(allow_files = True, doc = "Put over Mozilla's unofficial branding."),
        "fonts": attr.label_list(allow_files = [".otf", ".ttf"], doc = "For the program's own folder of fonts."),
        "mozconfig": attr.label(allow_single_file = True, mandatory = True),
        "project": attr.string(mandatory = True, values = ["browser", "js"]),
        "_cargo": attr.label(default = "@rust_for_plan9//:cargo", allow_single_file = True),
        "_elf2aout": attr.label(default = "//burrow:elf2aout", cfg = "exec", executable = True),
        "_libclang": attr.label(default = "@firefox_tools//:libclang"),
        "_patches": attr.label(default = "//burrow:patches"),
        "_python": attr.label(default = "@python_3_11//:python3", allow_single_file = True),
        "_python_files": attr.label(default = "@python_3_11//:files"),
        "_rust": attr.label(default = "@rust_for_plan9//:rust"),
        "_rust_std": attr.label(default = "//burrow/rust:std"),
        "_script": attr.label(default = "mozilla.sh", allow_single_file = True),
        "_sdk": attr.label(default = "//burrow/sdk"),
        "_source": attr.label(default = "@firefox_source//file", allow_single_file = True),
        "_tools": attr.label(default = "@firefox_tools//:tools"),
        "_widget": attr.label(default = "//burrow/browser:widget"),
    },
)
