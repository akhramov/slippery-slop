"""Builds Emacs for 9front."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")

# Where it will be installed. Emacs has to know when it is compiled, and again when it is dumped.
TOP = "/sys/lib/emacs9"

_JOBS = 8

def _build_resources(_os, _inputs):
    return {"cpu": _JOBS, "memory": 4000}

def _dump_resources(_os, _inputs):
    return {"cpu": 2, "memory": 5000}

def _emacs_build_impl(ctx):
    out = ctx.actions.declare_directory(ctx.label.name)
    sdk = ctx.files._sdk[0]
    header = [f for f in ctx.files._include if f.path.endswith("include/OS.h")][0]
    module = [
        library.static_library or library.pic_static_library
        for linked in ctx.attr.module[CcInfo].linking_context.linker_inputs.to_list()
        for library in linked.libraries
    ]
    args = ctx.actions.args()
    args.add_all([
        "OUT=" + out.path,
        "TOP=" + TOP,
        "JOBS={}".format(_JOBS),
        "SOURCE=" + ctx.file._source.path,
        "PATCH=" + ctx.file._patch.path,
        "SDK=" + sdk.path,
        "ELF2AOUT=" + ctx.executable._elf2aout.path,
        "SUPPORT=" + ctx.file.support.path,
        "HEADER=" + header.path,
        "LAUNCHER=" + ctx.file.launcher.path,
        "CONSOLE=" + ctx.file.console.path,
        "MODULE_VERSION=" + ctx.file.module_version.path,
    ])
    args.add_joined(module, join_with = " ", format_joined = "MODULE=%s")
    args.add_joined(ctx.files.lisp, join_with = " ", format_joined = "LISP=%s")
    args.add_joined(ctx.files.fonts, join_with = " ", format_joined = "FONTS=%s")
    ctx.actions.run_shell(
        outputs = [out],
        inputs = [ctx.file._script, ctx.file._source, ctx.file._patch, ctx.file.support, ctx.file.launcher, ctx.file.console, ctx.file.module_version, sdk] +
                 module + ctx.files._include + ctx.files.lisp + ctx.files.fonts,
        tools = [ctx.executable._elf2aout],
        arguments = [ctx.file._script.path, args],
        command = 'script=$1; shift; exec env "$@" sh "$script"',
        execution_requirements = {"block-network": "1"},
        mnemonic = "Emacs",
        progress_message = "Building %{label} with Emacs' own makefiles",
        resource_set = _build_resources,
        use_default_shell_env = True,
    )
    return [DefaultInfo(files = depset([out]))]

emacs_build = rule(
    implementation = _emacs_build_impl,
    doc = "A folder with temacs, which is Emacs before it has loaded its Lisp, and all that it needs.",
    attrs = {
        "console": attr.label(allow_single_file = True, mandatory = True, doc = "Gives a program a terminal."),
        "fonts": attr.label_list(allow_files = [".otf", ".ttf"]),
        "launcher": attr.label(allow_single_file = True, mandatory = True, doc = "Becomes the command emacs."),
        "lisp": attr.label_list(allow_files = [".el"], doc = "Put beside Emacs' own. site-load.el is loaded before the dump."),
        "module": attr.label(mandatory = True, providers = [CcInfo], doc = "Ghostel's native module, and the C that it uses."),
        "module_version": attr.label(allow_single_file = True, mandatory = True),
        "support": attr.label(allow_single_file = [".a"], mandatory = True, doc = "What Emacs takes for Haiku, and for termcap."),
        "_elf2aout": attr.label(default = "//burrow:elf2aout", cfg = "exec", executable = True),
        "_include": attr.label(default = ":include"),
        "_patch": attr.label(default = "9front.patch", allow_single_file = True),
        "_script": attr.label(default = "build.sh", allow_single_file = True),
        "_sdk": attr.label(default = "//burrow/sdk"),
        "_source": attr.label(default = "@emacs_source//file", allow_single_file = True),
    },
)

def _emacs_dump_impl(ctx):
    out = ctx.actions.declare_directory(ctx.label.name)
    args = ctx.actions.args()
    args.add_all([
        "OUT=" + out.path,
        "TOP=" + TOP,
        "BUILT=" + ctx.files.src[0].path,
        "IMAGE=" + ctx.file._image.path,
        "VM=" + ctx.executable._vm.path,
    ])
    ctx.actions.run_shell(
        outputs = [out],
        inputs = [ctx.file._script, ctx.file._image, ctx.files.src[0]],
        tools = [ctx.attr._vm[DefaultInfo].files_to_run],
        arguments = [ctx.file._script.path, args],
        command = 'script=$1; shift; exec env "$@" sh "$script"',
        # Only a computer with KVM can do it.
        execution_requirements = {"block-network": "1", "no-remote-exec": "1"},
        mnemonic = "EmacsDump",
        progress_message = "Dumping %{label} in 9front",
        resource_set = _dump_resources,
        use_default_shell_env = True,
    )
    return [DefaultInfo(files = depset([out]), runfiles = ctx.runfiles([out]))]

emacs_dump = rule(
    implementation = _emacs_dump_impl,
    doc = "Starts temacs in a 9front VM, and adds the file that it writes, from which Emacs starts fast.",
    attrs = {
        "src": attr.label(mandatory = True, doc = "Comes from emacs_build."),
        "_image": attr.label(default = "//burrow:image", allow_single_file = True),
        "_script": attr.label(default = "dump.sh", allow_single_file = True),
        "_vm": attr.label(default = "//burrow:vm", cfg = "exec", executable = True),
    },
)
