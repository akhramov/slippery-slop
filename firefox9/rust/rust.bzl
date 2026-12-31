"""Rust for 9front, by rules_rust."""

load("@rules_rust//rust:toolchain.bzl", "rust_stdlib_filegroup", "rust_toolchain")

_TARGET = "x86_64-unknown-linux-musl"

# Thread-local variables as in C++ here, and no red zone: see //firefox9:plan9.bzl.
_FLAGS = [
    "-Ztls-model=emulated",
    "-Crelocation-model=static",
    "-Cno-redzone=yes",
    "-Cforce-unwind-tables=yes",
]

# The crates of the standard library, with those that it depends on.
_STD = [
    "addr2line",
    "adler2",
    "alloc",
    "cfg_if",
    "compiler_builtins",
    "core",
    "gimli",
    "hashbrown",
    "libc",
    "memchr",
    "miniz_oxide",
    "object",
    "panic_abort",
    "panic_unwind",
    "rustc_demangle",
    "rustc_std_workspace_alloc",
    "rustc_std_workspace_core",
    "std",
    "std_detect",
    "unwind",
]

def _rust_std_impl(ctx):
    outs = [ctx.actions.declare_file("{}/lib{}.rlib".format(ctx.label.name, name)) for name in _STD]
    ctx.actions.run_shell(
        outputs = outs,
        inputs = ctx.files._rust,
        tools = [ctx.executable._cargo, ctx.file._wrapper],
        arguments = [ctx.executable._cargo.path, outs[0].dirname, ctx.file._wrapper.path],
        command = """
set -eu
root=$PWD
rust=$root/${{1%/sysroot/bin/cargo}}
work=$(mktemp -d)
export CARGO_HOME=$work/home RUSTC=$rust/sysroot/bin/rustc RUSTC_BOOTSTRAP=1
export RUSTC_WRAPPER=$root/$3 RUSTFLAGS="{flags} --remap-path-prefix=$root=."
mkdir -p $CARGO_HOME $work/crate/src
cat > $CARGO_HOME/config.toml <<END
[source.crates-io]
replace-with = "vendor"
[source.vendor]
directory = "$rust/vendor"
END
printf '[package]\nname = "empty"\nversion = "0.0.0"\nedition = "2021"\n' > $work/crate/Cargo.toml
echo '#![no_std]' > $work/crate/src/lib.rs
$rust/sysroot/bin/cargo build --quiet --release --offline -Zbuild-std=std,panic_unwind,panic_abort \
    --target {target} --manifest-path $work/crate/Cargo.toml --target-dir $work/target
for name in {crates}; do
    # Two crates of one name would need more than this.
    cp $work/target/{target}/release/deps/lib$name-*.rlib $2/lib$name.rlib
done
rm -rf $work
""".format(crates = " ".join(_STD), flags = " ".join(_FLAGS), target = _TARGET),
        mnemonic = "RustStd",
        progress_message = "Building Rust's standard library for 9front",
        use_default_shell_env = True,
    )
    return [DefaultInfo(files = depset(outs))]

rust_std = rule(
    implementation = _rust_std_impl,
    doc = "Rust's standard library for 9front.",
    attrs = {
        "_cargo": attr.label(
            default = "@rust_for_plan9//:cargo",
            allow_single_file = True,
            cfg = "exec",
            executable = True,
        ),
        "_rust": attr.label(default = "@rust_for_plan9//:rust", cfg = "exec"),
        "_wrapper": attr.label(default = ":std-rustc.sh", allow_single_file = True),
    },
)

def plan9_rust_toolchain(name):
    """The toolchain of rules_rust for 9front."""
    rust_std(
        name = "std",
        visibility = [Label("//firefox9:__subpackages__")],
    )
    rust_stdlib_filegroup(
        name = "stdlib",
        srcs = [":std"],
    )
    rust_toolchain(
        name = name + "_impl",
        allocator_library = None,
        binary_ext = "",
        default_edition = "2021",
        dylib_ext = ".so",
        env = {"RUSTC_BOOTSTRAP": "1"},
        exec_triple = "x86_64-unknown-linux-gnu",
        extra_rustc_flags = _FLAGS,
        global_allocator_library = None,
        rust_doc = "@rust_for_plan9//:rustdoc",
        rust_std = ":stdlib",
        rustc = "@rust_for_plan9//:rustc",
        rustc_lib = "@rust_for_plan9//:rustc_lib",
        staticlib_ext = ".a",
        stdlib_linkflags = [],
        target_triple = _TARGET,
    )
    native.toolchain(
        name = name,
        exec_compatible_with = [
            "@platforms//cpu:x86_64",
            "@platforms//os:linux",
        ],
        target_compatible_with = [
            Label("//firefox9:plan9"),
            "@platforms//cpu:x86_64",
        ],
        toolchain = name + "_impl",
        toolchain_type = "@rules_rust//rust:toolchain_type",
    )
