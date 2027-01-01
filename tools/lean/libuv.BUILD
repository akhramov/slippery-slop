load("@rules_cc//cc:cc_library.bzl", "cc_library")

cc_library(
    name = "headers",
    hdrs = glob(["include/**/*.h"]),
    includes = ["include"],
    visibility = ["//visibility:public"],
)

# For Linux only.
cc_library(
    name = "uv",
    srcs = glob([
        "src/*.c",
        "src/*.h",
        "src/unix/*.h",
    ]) + ["src/unix/{}.c".format(name) for name in [
        "async",
        "core",
        "dl",
        "fs",
        "getaddrinfo",
        "getnameinfo",
        "linux",
        "loop",
        "loop-watcher",
        "pipe",
        "poll",
        "process",
        "procfs-exepath",
        "proctitle",
        "random-devurandom",
        "random-getrandom",
        "random-sysctl-linux",
        "signal",
        "stream",
        "tcp",
        "thread",
        "tty",
        "udp",
    ]],
    hdrs = glob(["include/**/*.h"]),
    copts = [
        "-O2",
        "-w",
        "-ffunction-sections",
        "-fdata-sections",
    ],
    includes = [
        "include",
        "src",
    ],
    local_defines = [
        "_GNU_SOURCE",
        "_FILE_OFFSET_BITS=64",
    ],
    visibility = ["//visibility:public"],
)
