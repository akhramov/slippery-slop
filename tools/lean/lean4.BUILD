load("@rules_cc//cc:cc_library.bzl", "cc_library")
load("@slop//tools/lean:core.bzl", "lean_core_c")

# Without mimalloc, and without functions that this compiler has but cannot translate for ARM.
genrule(
    name = "headers",
    srcs = ["src/include/lean/lean.h"],
    outs = [
        "include/githash.h",
        "include/lean/config.h",
        "include/lean/lean.h",
        "include/lean/version.h",
    ],
    cmd = r"""
sed -E 's/__has_builtin\(__builtin_elementwise_(minimum|maximum)\)/0/' $< > $(location include/lean/lean.h)
echo '#define LEAN_GITHASH "6be762c4573d467cf3159beda61a8e74cc269a36"' > $(location include/githash.h)
printf '#pragma once\n#include <lean/version.h>\n#define LEAN_IS_STAGE0 0\n' > $(location include/lean/config.h)
cat > $(location include/lean/version.h) << 'END'
#pragma once
#define LEAN_VERSION_MAJOR 4
#define LEAN_VERSION_MINOR 37
#define LEAN_VERSION_PATCH 1
#define LEAN_VERSION_IS_RELEASE 1
#define LEAN_SPECIAL_VERSION_DESC ""
#define LEAN_VERSION_STRING "4.37.1"
#define LEAN_PLATFORM_TARGET "arm-unknown-linux-musleabihf"
#define LEAN_MANUAL_ROOT "https://lean-lang.org/doc/reference/4.37.1/"
END
""",
)

# OpenSSL is left out, as Lean itself does for browsers.
genrule(
    name = "without_openssl",
    outs = ["without_openssl.cpp"],
    cmd = r"printf '#define LEAN_EMSCRIPTEN\n#include \"runtime/openssl.cpp\"\n' > $@",
)

# Init, and what hash maps need of Std. The linker takes only what is used.
lean_core_c(
    name = "core_c",
    srcs = glob([
        "src/Init.lean",
        "src/Init/**/*.lean",
        "src/Std/Data/**/*.lean",
        "src/Std/Internal/ForIn/**/*.lean",
    ]),
    visibility = ["//visibility:public"],
)

# The rest of Lean.
lean_core_c(
    name = "lean_c",
    srcs = glob(
        [
            "src/Lean.lean",
            "src/Lean/**/*.lean",
            "src/Std.lean",
            "src/Std/**/*.lean",
        ],
        exclude = [
            "src/Std/Data/**/*.lean",
            "src/Std/Internal/ForIn/**/*.lean",
        ],
    ),
    tags = ["manual"],
    visibility = ["//visibility:public"],
)

# All of Lean, for browsers: with 64-bit memory, no threads, and its own big numbers and not GMP.
cc_library(
    name = "wasm",
    srcs = [
        ":core_c",
        ":lean_c",
    ] + glob(
        [
            "src/initialize/*.cpp",
            "src/kernel/*.cpp",
            "src/library/**/*.cpp",
            "src/runtime/*.cpp",
            "src/runtime/uv/*.cpp",
            "src/util/*.cpp",
        ],
        exclude = ["src/runtime/mimalloc.cpp"],
    ),
    hdrs = [
        ":headers",
        "src/include/lean/lean_gmp.h",
        "src/include/lean/lean_libuv.h",
    ],
    conlyopts = ["-Os"],
    copts = [
        "-w",
        "-sMEMORY64=1",
        "-fwasm-exceptions",
    ],
    cxxopts = [
        "-O2",
        "-std=c++20",
        "-fexceptions",
    ],
    includes = [
        "include",
        "src",
        "src/include",
    ],
    local_defines = [
        "LEANLEET",
        "LEAN_BUILD_TYPE=\\\"Release\\\"",
        "LEAN_EMSCRIPTEN",
        "LEAN_EXPORTING",
        "_FILE_OFFSET_BITS=64",
    ],
    tags = ["manual"],
    target_compatible_with = ["@platforms//os:emscripten"],
    textual_hdrs = glob(["src/**/*.h"]),
    visibility = ["//visibility:public"],
    deps = ["@libuv_source//:headers"],
)

# In one library, as its parts refer to each other in circles.
cc_library(
    name = "runtime",
    srcs = [
        ":core_c",
        ":without_openssl",
    ] + glob(
        [
            "src/runtime/*.cpp",
            "src/runtime/uv/*.cpp",
        ],
        exclude = [
            "src/runtime/mimalloc.cpp",
            "src/runtime/openssl.cpp",
        ],
    ),
    hdrs = [
        ":headers",
        "src/include/lean/lean_gmp.h",
        "src/include/lean/lean_libuv.h",
    ],
    copts = [
        "-O2",
        "-w",
        "-ffunction-sections",
        "-fdata-sections",
    ],
    cxxopts = ["-std=c++20"],
    includes = [
        "include",
        "src",
        "src/include",
    ],
    local_defines = [
        "LEAN_MULTI_THREAD",
        "_FILE_OFFSET_BITS=64",
    ],
    textual_hdrs = glob([
        "src/runtime/**/*.h",
        "src/util/*.h",
    ]) + ["src/runtime/openssl.cpp"],
    visibility = ["//visibility:public"],
    deps = ["@libuv_source//:uv"],
)
