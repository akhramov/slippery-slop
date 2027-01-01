# Part of emacs9, GNU Emacs for 9front.
# SPDX-License-Identifier: GPL-3.0-or-later

load("@rules_zig//zig:defs.bzl", "zig_binary", "zig_library")

package(default_visibility = ["//visibility:public"])

exports_files([
    "LICENSE.md",
    "licenses/LICENSE_Bjoern_Hoehrmann",
    "licenses/LICENSE_unicode",
])

zig_library(
    name = "types",
    import_name = "types.zig",
    main = "src/types.zig",
)

# For uucode's own build, storage.zig is a module too, and the two import each other. Here config has it:
# see uucode.patch.
zig_library(
    name = "config",
    srcs = [
        "src/components.zig",
        "src/fields.zig",
        "src/multi_slice.zig",
        "src/quirks.zig",
        "src/storage.zig",
        "src/ucd_inputs.zig",
    ],
    import_name = "config.zig",
    main = "src/config.zig",
    deps = [":types"],
)

zig_binary(
    name = "generate",
    main = "src/generate.zig",
    # Zig's own code generator crashes on tables of this size.
    zigopts = ["-fllvm"],
    deps = [
        ":config",
        "@libghostty_vt//:uucode_config",
    ],
)

genrule(
    name = "generated",
    srcs = glob(["ucd/**"]),
    outs = ["tables.zig"],
    # It looks for ucd in its folder.
    cmd = "root=$$PWD; cd $$(dirname $(execpath ucd/UnicodeData.txt))/..; $$root/$(execpath :generate) $$root/$@",
    message = "Making Unicode tables",
    tools = [":generate"],
)

zig_library(
    name = "tables",
    main = "tables.zig",
    deps = [
        ":config",
        "@libghostty_vt//:uucode_config",
    ],
)

zig_library(
    name = "uucode",
    srcs = [
        "src/ascii.zig",
        "src/code_point.zig",
        "src/get.zig",
        "src/grapheme.zig",
        "src/utf8.zig",
    ],
    main = "src/root.zig",
    deps = [
        ":config",
        ":tables",
        ":types",
    ],
)
