// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! What Ghostty's build.zig writes for libghostty-vt, without SIMD, which wants C++.

pub const Artifact = enum (u1) {
    ghostty = 0,
    lib = 1,
};
pub const artifact: Artifact = .lib;
pub const c_abi: bool = false;
pub const oniguruma: bool = false;
pub const simd: bool = false;
pub const slow_runtime_safety: bool = false;
pub const tmux_control_mode: bool = false;
pub const snapshot: bool = true;
pub const formatter: bool = true;
pub const selection: bool = true;
pub const search: bool = true;
pub const render_state: bool = true;
pub const input_encode: bool = true;
pub const color: bool = true;
pub const grid_introspection: bool = true;
pub const glyph_protocol: bool = true;
pub const kitty_graphics: bool = true;
pub const version_string: []const u8 = "1.0.2";
pub const version_major: usize = 1;
pub const version_minor: usize = 0;
pub const version_patch: usize = 2;
pub const version_pre: ?[]const u8 = null;
pub const version_build: ?[]const u8 = null;
