// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! Stands for ghostel's file of this name, which runs programs on a Linux pseudo-terminal. 9front has
//! none, so Emacs starts them (see lisp/plan9.el), and nothing here is ever reached.

const std = @import("std");
const backend_types = @import("backend_types.zig");
const RefCount = @import("RefCount.zig").RefCount;
const emacs = @import("emacs.zig");
const GhostelTerm = @import("GhostelTerm.zig");

const Self = @This();

pub const ChannelFd = std.posix.fd_t;
pub const ProcessParams = backend_types.ProcessParams;

pub const ChildProcess = struct {
    refcount: RefCount(ChildProcess) = .init(1),

    pub fn destroy(_: *ChildProcess) void {}

    pub fn pidValue(_: *const ChildProcess) i64 {
        return 0;
    }

    pub fn terminate(_: *ChildProcess) !void {
        return error.Unsupported;
    }
};

refcount: RefCount(Self) = .init(1),

pub fn init(
    _: *Self,
    _: std.mem.Allocator,
    _: std.Io,
    _: backend_types.WinSize,
    _: ProcessParams,
    _: *GhostelTerm,
    _: ChannelFd,
) !*ChildProcess {
    return error.Unsupported;
}

pub fn ptyWrite(_: *Self, _: emacs.Env, _: []const u8) !void {
    return error.Unsupported;
}

pub fn ptyWriteFromTerminal(_: *Self, _: []const u8) void {}

pub fn resizePty(_: *Self, _: backend_types.WinSize) !void {
    return error.Unsupported;
}

pub fn foregroundPgid(_: *Self) !?i32 {
    return null;
}

pub fn isPasswordMode(_: *Self) !bool {
    return false;
}

pub fn requestStop(_: *Self) void {}

pub fn waitForReaders() void {}

pub fn destroy(_: *Self) void {}
