#!/bin/sh
# Part of emacs9, GNU Emacs for 9front.
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Lets temacs load its Lisp in a 9front VM and write emacs.pdmp, and puts all in OUT. emacs9.bzl sets
# the variables.
set -eu
work=$(mktemp -d "$PWD/work.XXXXXX")
name=${TOP##*/}
cp -rL "$BUILT" "$work/$name"
chmod -R u+w "$work/$name"
if ! "$VM" "$IMAGE" --timeout 120 --log "$work/log" --files "$work/$name" \
	--run "mkdir -p $TOP && bind -c /n/files/$name $TOP && cd $TOP/lisp" \
	"../temacs -batch -l loadup '--temacs=pdump' >/tmp/log >[2=1] || {tail /tmp/log; exit dump}" \
	--fetch "$TOP/emacs.pdmp" --to "$work" >"$work/said" 2>&1; then
	tail -40 "$work/said" >&2
	exit 1
fi
mv "$work$TOP/emacs.pdmp" "$work/$name/"
mv "$work/$name/temacs" "$work/$name/emacs"
chmod a+r "$work/$name/emacs.pdmp"
cp -R "$work/$name/." "$OUT/"
