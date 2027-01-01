"""The table of compiled functions that Lean's interpreter needs in WebAssembly."""

def _lean_symbols_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".c")
    srcs = [f for f in ctx.files.srcs if any([d in f.path for d in ctx.attr.only])]
    args = ctx.actions.args()
    args.add(out)
    args.add_all(srcs)
    ctx.actions.run(
        executable = ctx.executable._symbols,
        arguments = [args],
        inputs = srcs,
        outputs = [out],
        mnemonic = "LeanSymbols",
    )
    return [DefaultInfo(files = depset([out]))]

lean_symbols = rule(
    doc = "C with `leanleet_symbol`, which finds what is in `srcs` by name.",
    implementation = _lean_symbols_impl,
    attrs = {
        "only": attr.string_list(mandatory = True, doc = "What the path of a source has to have one of."),
        "srcs": attr.label_list(allow_files = [".c"], mandatory = True),
        "_symbols": attr.label(default = "//leanleet/wasm:symbols", executable = True, cfg = "exec"),
    },
)
