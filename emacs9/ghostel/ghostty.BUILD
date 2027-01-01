# Part of emacs9, GNU Emacs for 9front.
# SPDX-License-Identifier: GPL-3.0-or-later

load("@rules_zig//zig:defs.bzl", "zig_binary", "zig_library")

package(default_visibility = ["//visibility:public"])

exports_files(["LICENSE"])

# What Ghostty wants to know of Unicode.
zig_library(
    name = "uucode_config",
    import_name = "build_config",
    main = "src/build/uucode_config.zig",
    deps = ["@uucode//:config"],
)

# Programs that write Zig.
TABLES = {
    "props": "unicode_tables",
    "symbols": "symbols_tables",
}

[
    zig_binary(
        name = name + "_unigen",
        srcs = glob(
            ["src/unicode/*.zig"],
            exclude = ["src/unicode/{}_uucode.zig".format(name)],
        ),
        main = "src/unicode/{}_uucode.zig".format(name),
        zigopts = ["-fllvm"],
        deps = ["@uucode"],
    )
    for name in TABLES
]

[
    genrule(
        name = "generated_" + name,
        outs = [name + ".zig"],
        cmd = "$(execpath :{}_unigen) >$@".format(name),
        message = "Making Unicode tables",
        tools = [":{}_unigen".format(name)],
    )
    for name in TABLES
]

[
    zig_library(
        name = module,
        main = name + ".zig",
    )
    for name, module in TABLES.items()
]

zig_library(
    name = "build_options",
    main = "build_options.zig",
)

zig_library(
    name = "terminal_options",
    main = "terminal_options.zig",
)

zig_library(
    name = "wuffs",
    srcs = glob(
        ["pkg/wuffs/src/*.zig"],
        exclude = ["pkg/wuffs/src/main.zig"],
    ),
    main = "pkg/wuffs/src/main.zig",
    deps = ["@wuffs//:wuffs_c"],
)

zig_library(
    name = "ghostty-vt",
    srcs = glob(
        ["src/**/*.zig"],
        exclude = ["src/lib_vt.zig"],
    ),
    extra_srcs = ["src/terminal/res/rgb.txt"],
    main = "src/lib_vt.zig",
    deps = [
        ":build_options",
        ":symbols_tables",
        ":terminal_options",
        ":unicode_tables",
        ":wuffs",
        "@uucode",
    ],
)
