// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! Stands for ghostel's file of this name. Only Emacs' own thread uses the module here, so there is nobody
//! to lock out. The original asks Linux for the thread's number, past the C library.

const std = @import("std");
const Self = @This();

pub fn lock(_: *Self, _: std.Io) !void {}

pub fn lockUncancelable(_: *Self, _: std.Io) void {}

pub fn unlock(_: *Self, _: std.Io) void {}
