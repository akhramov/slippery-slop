"""How ytunes' modules become targets."""

load("@rules_lean4//lean:defs.bzl", "lean_library")

def lean_module(name, src = None, deps = []):
    """A Lean module, named after its path without `.lean`."""
    lean_library(
        name = name,
        src = src or name + ".lean",
        module = name.replace("/", "."),
        deps = deps,
    )

def _source_list_impl(ctx):
    out = ctx.actions.declare_file("Ytunes/Sources.lean")
    ctx.actions.write(out, "\n".join(
        ["import Ytunes.Source"] +
        ["import " + m for m in ctx.attr.modules] +
        ["", "def Ytunes.Sources.all : List Podcast.Source := [%s]" % ", ".join([m + ".source" for m in ctx.attr.modules]), ""],
    ))
    return [DefaultInfo(files = depset([out]))]

source_list = rule(
    doc = "Writes the module that lists the podcast sources.",
    implementation = _source_list_impl,
    attrs = {"modules": attr.string_list()},
)
