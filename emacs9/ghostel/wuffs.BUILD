# Part of emacs9, GNU Emacs for 9front.
# SPDX-License-Identifier: GPL-3.0-or-later

load("@rules_cc//cc:cc_library.bzl", "cc_library")
load("@rules_zig//zig:defs.bzl", "zig_c_library")
load("@//burrow:plan9.bzl", "COPTS")

package(default_visibility = ["//visibility:public"])

exports_files(["LICENSE-MIT"])

# Wuffs is one C file, which is its own header.
cc_library(
    name = "header",
    hdrs = ["release/c/wuffs-v0.4.c"],
    defines = ["WUFFS_CONFIG__MODULES"] + ["WUFFS_CONFIG__MODULE__" + name for name in [
        "ADLER32",
        "AUX__BASE",
        "AUX__IMAGE",
        "BASE",
        "CRC32",
        "DEFLATE",
        "JPEG",
        "PNG",
        "ZLIB",
    ]],
)

cc_library(
    name = "wuffs",
    srcs = ["release/c/wuffs-v0.4.c"],
    copts = COPTS,
    linkstatic = True,
    local_defines = ["WUFFS_IMPLEMENTATION"],
    deps = [":header"],
)

zig_c_library(
    name = "wuffs_c",
    cdeps = [
        ":header",
        ":wuffs",
    ],
    copts = [
        "-target",
        "x86_64-linux-musl",
    ],
)
