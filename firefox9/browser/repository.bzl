"""What Firefox's build wants besides compilers: nasm, Node.js, cbindgen and a libclang for bindgen."""

_CONDA = "https://conda.anaconda.org/conda-forge/linux-64/{}.conda"

def _firefox_tools_impl(rctx):
    for name, sha256 in rctx.attr.conda.items():
        # A zip with the files in a tar.
        rctx.download_and_extract(_CONDA.format(name), output = "conda/" + name, sha256 = sha256, type = "zip")
        rctx.extract("conda/{0}/pkg-{0}.tar.zst".format(name), output = "sysroot")
    rctx.delete("conda")

    rctx.download_and_extract(
        "https://nodejs.org/dist/v{0}/node-v{0}-linux-x64.tar.xz".format(rctx.attr.node_version),
        output = "node",
        sha256 = rctx.attr.node_sha256,
        strip_prefix = "node-v{}-linux-x64".format(rctx.attr.node_version),
    )

    crate = "cbindgen-" + rctx.attr.cbindgen_version
    rctx.download_and_extract(
        "https://static.crates.io/crates/cbindgen/{}.crate".format(crate),
        output = "cbindgen",
        sha256 = rctx.attr.cbindgen_sha256,
        strip_prefix = crate,
        type = "tar.gz",
    )
    cargo = rctx.path(rctx.attr._cargo)

    # The Cargo.lock in there has the hashes of what it depends on.
    done = rctx.execute(
        [cargo, "install", "--quiet", "--locked", "--path", "cbindgen", "--root", "cbindgen/installed"],
        environment = {
            "CARGO_HOME": str(rctx.path("home")),
            "CARGO_TARGET_DIR": str(rctx.path("target")),
            "RUSTC": str(cargo.dirname.get_child("rustc")),
        },
        timeout = 1200,
    )
    if done.return_code != 0:
        fail("cargo install cbindgen: " + done.stderr)
    rctx.delete("home")
    rctx.delete("target")

    rctx.symlink("sysroot/lib/libclang.so.13", "sysroot/lib/libclang.so")
    rctx.symlink("cbindgen/installed/bin/cbindgen", "bin/cbindgen")
    rctx.symlink("node/bin/node", "bin/node")
    rctx.symlink("sysroot/bin/nasm", "bin/nasm")
    rctx.file("BUILD.bazel", """\
filegroup(
    name = "tools",
    srcs = [
        "bin/cbindgen",
        "bin/nasm",
        "bin/node",
    ],
    visibility = ["//visibility:public"],
)

filegroup(
    name = "libclang",
    srcs = glob(["sysroot/lib/*.so*"]),
    visibility = ["//visibility:public"],
)
""")

firefox_tools = repository_rule(
    implementation = _firefox_tools_impl,
    attrs = {
        "cbindgen_sha256": attr.string(mandatory = True),
        "cbindgen_version": attr.string(mandatory = True),
        "conda": attr.string_dict(doc = "Hashes of packages by their names.", mandatory = True),
        "node_sha256": attr.string(mandatory = True),
        "node_version": attr.string(mandatory = True),
        "_cargo": attr.label(default = "@rust_for_plan9//:sysroot/bin/cargo"),
    },
)
