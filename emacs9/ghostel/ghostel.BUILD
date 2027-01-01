# Part of emacs9, GNU Emacs for 9front.
# SPDX-License-Identifier: GPL-3.0-or-later

load("@rules_cc//cc:cc_library.bzl", "cc_library")
load("@rules_zig//zig:defs.bzl", "zig_c_library", "zig_static_library")
load("@//burrow:plan9.bzl", "COPTS")

package(default_visibility = ["//visibility:public"])

TARGET = [
    "-target",
    "x86_64-linux-musl",
]

cc_library(
    name = "emacs_h",
    hdrs = ["src/emacs.h"],
    includes = ["vendor"],
    textual_hdrs = ["vendor/emacs-module.h"],
)

zig_c_library(
    name = "emacs_c",
    cdeps = [":emacs_h"],
    copts = TARGET,
)

cc_library(
    name = "posix_h",
    hdrs = ["src/posix.h"],
)

zig_c_library(
    name = "posix_c",
    cdeps = [":posix_h"],
    copts = TARGET,
)

cc_library(
    name = "stb_h",
    hdrs = ["src/stb.h"],
    includes = ["vendor/stb"],
    textual_hdrs = glob(["vendor/stb/*.h"]) + ["src/stb_resize.h"],
)

# Pictures.
cc_library(
    name = "stb",
    srcs = ["src/stb_image.c"],
    copts = COPTS,
    linkstatic = True,
    local_defines = ["STBI_NO_THREAD_LOCALS"],
    deps = [":stb_h"],
)

zig_c_library(
    name = "stb_image_c",
    cdeps = [
        ":stb",
        ":stb_h",
    ],
    copts = TARGET,
)

zig_static_library(
    name = "ghostel",
    srcs = glob(
        ["src/*.zig"],
        exclude = ["src/module.zig"],
    ),
    # Emacs has one already.
    compiler_runtime = "exclude",
    main = "src/module.zig",
    strip_debug_symbols = True,
    # These hold for the modules below too. No red zone, since the kernel delivers notes on the stack.
    zigopts = [
        "-mno-red-zone",
        "-fno-stack-check",
        "-fno-PIC",
        "-fomit-frame-pointer",
        "-ffunction-sections",
        "-fdata-sections",
    ],
    deps = [
        ":emacs_c",
        ":posix_c",
        ":stb_image_c",
        "@libghostty_vt//:ghostty-vt",
        "@rules_zig//zig/lib:libc",
    ],
)

# Ghostel's Lisp looks at it before it loads the module.
genrule(
    name = "version",
    srcs = ["src/version.zig"],
    outs = ["ghostel-module.version"],
    cmd = "sed -n 's/^pub const version = \"\\(.*\\)\";/\\1/p' $< >$@",
)
