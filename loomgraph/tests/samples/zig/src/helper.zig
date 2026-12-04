pub const Helper = struct {
    pub fn init() Helper {
        return .{};
    }

    pub fn help(self: Helper, n: u32) void {
        _ = self;
        _ = n;
    }

    fn hidden() void {}
};
