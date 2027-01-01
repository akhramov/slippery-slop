"""Rust, with the source of its standard library and what that depends on."""

VERSION = "1.94.1"
HOST = "x86_64-unknown-linux-gnu"

# Archive, and the folder in it that belongs in the sysroot.
_PARTS = {
    "cargo-{v}-{h}": "cargo",
    "rust-src-{v}": "rust-src",
    "rust-std-{v}-{h}": "rust-std-{h}",
    "rustc-{v}-{h}": "rustc",
}

def _rust_repository_impl(rctx):
    for archive, folder in _PARTS.items():
        name = archive.format(v = VERSION, h = HOST)
        rctx.download_and_extract(
            "https://static.rust-lang.org/dist/{}.tar.xz".format(name),
            output = "sysroot",
            sha256 = rctx.attr.sha256[folder.format(h = "host")],
            strip_prefix = "{}/{}".format(name, folder.format(h = HOST)),
        )

    # Cargo.lock has the hashes of all this.
    done = rctx.execute(
        [
            "sysroot/bin/cargo",
            "vendor",
            "--locked",
            "--manifest-path",
            "sysroot/lib/rustlib/src/rust/library/Cargo.toml",
            "vendor",
        ],
        environment = {
            "CARGO_HOME": str(rctx.path("home")),
            "RUSTC": str(rctx.path("sysroot/bin/rustc")),
            "RUSTC_BOOTSTRAP": "1",
        },
        timeout = 600,
    )
    if done.return_code != 0:
        fail("cargo vendor: " + done.stderr)
    rctx.delete("home")
    rctx.file("BUILD.bazel", """\
filegroup(
    name = "cargo",
    srcs = ["sysroot/bin/cargo"],
    visibility = ["//visibility:public"],
)

# As folders, since there are tens of thousands of files.
filegroup(
    name = "rust",
    srcs = ["sysroot", "vendor"],
    visibility = ["//visibility:public"],
)

filegroup(
    name = "rustc",
    srcs = ["sysroot/bin/rustc"],
    visibility = ["//visibility:public"],
)

filegroup(
    name = "rustdoc",
    srcs = ["sysroot/bin/rustdoc"],
    visibility = ["//visibility:public"],
)

filegroup(
    name = "rustc_lib",
    srcs = glob(["sysroot/lib/*.so"]),
    visibility = ["//visibility:public"],
)
""")

rust_repository = repository_rule(
    implementation = _rust_repository_impl,
    attrs = {"sha256": attr.string_dict(mandatory = True)},
)
