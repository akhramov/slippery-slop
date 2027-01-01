"""Sources of a library, but for some."""

def _without_impl(ctx):
    left = {name: True for name in ctx.attr.names}
    files = []
    for f in ctx.files.srcs:
        found = [name for name in ctx.attr.names if f.path.endswith("/" + name)]
        for name in found:
            left.pop(name, None)
        if not found:
            files.append(f)
    if left:
        fail("not among the sources: " + ", ".join(left.keys()))
    return [DefaultInfo(files = depset(files))]

without = rule(
    implementation = _without_impl,
    attrs = {
        "srcs": attr.label_list(allow_files = True, mandatory = True),
        "names": attr.string_list(doc = "Ends of the paths to leave out.", mandatory = True),
    },
)
