const std = @import("std");
const util = @import("util/strings.zig");
const Helper = @import("helper.zig").Helper;
const trim = util.trim;
const helpers = @import("helper.zig");
const shared = helpers.Helper.init();

pub const max_count = 10;

pub const Runner = struct {
    const Self = @This();

    helper: Helper,
    count: u32,

    pub fn init(h: Helper) Runner {
        return .{ .helper = h, .count = 0 };
    }

    // Each case in its own method.
    pub fn run(self: *Self, items: []const u8) void {
        _ = util.trim(items);
        _ = trim(items);
        _ = step(1);
        self.stop();
    }

    pub fn build(self: *Self) void {
        const h = Helper.init();
        h.help(3);
        var r = Runner.init(h);
        r.stop();
        self.helper.help(4);
        reset();
    }

    // None of these lands anywhere: `f` is a parameter, `x` a payload,
    // `print` is the standard library's, `hidden` is not `pub`, `upper`
    // is not in this file.
    pub fn halt(self: *Self, f: *const fn () void, xs: []Helper) void {
        _ = self;
        f();
        for (xs) |x| {
            x.help(5);
        }
        std.debug.print("x", .{});
        Helper.hidden();
        _ = upper("x");
    }

    fn reset() void {}

    fn stop(self: *Self) void {
        _ = self;
    }

    // A type inside an imported file, and a value the container holds.
    pub fn share(self: *Self) void {
        _ = self;
        _ = helpers.Helper.init();
        shared.help(6);
    }
};

fn step(n: u32) u32 {
    return n + 1;
}

test "runs" {
    var r = Runner.init(Helper.init());
    r.run("x");
}
