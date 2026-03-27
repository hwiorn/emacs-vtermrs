const std = @import("std");
const ghostty_input = @import("ghostty_src/input.zig");
const terminal = @import("ghostty_src/terminal/main.zig");

const Allocator = std.mem.Allocator;

const TerminalHandle = struct {
    alloc: Allocator,
    terminal: terminal.Terminal,
    stream: terminal.Stream(*Handler),
    handler: Handler,
    default_fg: terminal.color.RGB,
    default_bg: terminal.color.RGB,
    viewport_top_y_screen: u32,
    has_viewport_top_y_screen: bool,

    fn init(alloc: Allocator, cols: u16, rows: u16) !*TerminalHandle {
        const handle = try alloc.create(TerminalHandle);
        errdefer alloc.destroy(handle);

        const t = try terminal.Terminal.init(alloc, .{
            .cols = cols,
            .rows = rows,
        });
        errdefer {
            var tmp = t;
            tmp.deinit(alloc);
        }

        handle.* = .{
            .alloc = alloc,
            .terminal = t,
            .handler = .{ .terminal = undefined },
            .stream = undefined,
            .default_fg = .{ .r = 0xFF, .g = 0xFF, .b = 0xFF },
            .default_bg = .{ .r = 0x00, .g = 0x00, .b = 0x00 },
            .viewport_top_y_screen = 0,
            .has_viewport_top_y_screen = true,
        };
        handle.handler.terminal = &handle.terminal;
        handle.stream = terminal.Stream(*Handler).init(&handle.handler);
        handle.stream.parser.osc_parser.alloc = alloc;
        return handle;
    }

    fn deinit(self: *TerminalHandle) void {
        self.stream.deinit();
        self.terminal.deinit(self.alloc);
        self.alloc.destroy(self);
    }
};

const Handler = struct {
    terminal: *terminal.Terminal,

    pub fn print(self: *Handler, c: u21) !void {
        try self.terminal.print(c);
    }

    pub fn backspace(self: *Handler) !void {
        self.terminal.backspace();
    }

    pub fn horizontalTab(self: *Handler, count: u16) !void {
        for (0..@as(usize, count)) |_| {
            try self.terminal.horizontalTab();
        }
    }

    pub fn linefeed(self: *Handler) !void {
        try self.terminal.linefeed();
    }

    pub fn carriageReturn(self: *Handler) !void {
        self.terminal.carriageReturn();
    }

    pub fn setAttribute(self: *Handler, attr: terminal.Attribute) !void {
        try self.terminal.setAttribute(attr);
    }

    pub fn invokeCharset(
        self: *Handler,
        active: terminal.CharsetActiveSlot,
        slot: terminal.CharsetSlot,
        single: bool,
    ) !void {
        self.terminal.invokeCharset(active, slot, single);
    }

    pub fn configureCharset(self: *Handler, slot: terminal.CharsetSlot, set: terminal.Charset) !void {
        self.terminal.configureCharset(slot, set);
    }

    pub fn handleColorOperation(
        self: *Handler,
        op: terminal.osc.color.Operation,
        requests: *const terminal.osc.color.List,
        terminator: terminal.osc.Terminator,
    ) !void {
        _ = op;
        _ = terminator;

        if (requests.count() == 0) return;

        var it = requests.constIterator(0);
        while (it.next()) |req| {
            switch (req.*) {
                .set => |set| switch (set.target) {
                    .palette => |i| {
                        self.terminal.color_palette.colors[i] = set.color;
                        self.terminal.color_palette.mask.set(i);
                        self.terminal.flags.dirty.palette = true;
                    },
                    else => {},
                },
                .reset => |target| switch (target) {
                    .palette => |i| {
                        self.terminal.color_palette.colors[i] = self.terminal.default_palette[i];
                        self.terminal.color_palette.mask.unset(i);
                        self.terminal.flags.dirty.palette = true;
                    },
                    else => {},
                },
                .reset_palette => {
                    const mask = &self.terminal.color_palette.mask;
                    var mask_iterator = mask.iterator(.{});
                    while (mask_iterator.next()) |idx| {
                        const i: usize = idx;
                        self.terminal.color_palette.colors[i] = self.terminal.default_palette[i];
                    }
                    self.terminal.color_palette.mask = .initEmpty();
                    self.terminal.flags.dirty.palette = true;
                },
                else => {},
            }
        }
    }

    pub fn setCursorLeft(self: *Handler, amount: u16) !void {
        self.terminal.cursorLeft(amount);
    }

    pub fn setCursorRight(self: *Handler, amount: u16) !void {
        self.terminal.cursorRight(amount);
    }

    pub fn setCursorDown(self: *Handler, amount: u16, carriage: bool) !void {
        self.terminal.cursorDown(amount);
        if (carriage) self.terminal.carriageReturn();
    }

    pub fn setCursorUp(self: *Handler, amount: u16, carriage: bool) !void {
        self.terminal.cursorUp(amount);
        if (carriage) self.terminal.carriageReturn();
    }

    pub fn setCursorCol(self: *Handler, col: u16) !void {
        self.terminal.setCursorPos(self.terminal.screen.cursor.y + 1, col);
    }

    pub fn setCursorRow(self: *Handler, row: u16) !void {
        self.terminal.setCursorPos(row, self.terminal.screen.cursor.x + 1);
    }

    pub fn setCursorPos(self: *Handler, row: u16, col: u16) !void {
        self.terminal.setCursorPos(row, col);
    }

    pub fn eraseDisplay(self: *Handler, mode: terminal.EraseDisplay, protected: bool) !void {
        self.terminal.eraseDisplay(mode, protected);
    }

    pub fn eraseLine(self: *Handler, mode: terminal.EraseLine, protected: bool) !void {
        self.terminal.eraseLine(mode, protected);
    }

    pub fn startHyperlink(self: *Handler, uri: []const u8, id: ?[]const u8) !void {
        try self.terminal.screen.startHyperlink(uri, id);
    }

    pub fn endHyperlink(self: *Handler) !void {
        self.terminal.screen.endHyperlink();
    }

    pub fn setMode(self: *Handler, mode: terminal.Mode, enabled: bool) !void {
        const prev = self.terminal.modes.get(mode);
        self.terminal.modes.set(mode, enabled);

        if (prev != enabled) {
            switch (mode) {
                .reverse_colors => self.terminal.flags.dirty.reverse_colors = true,
                else => {},
            }
        }

        switch (mode) {
            .alt_screen_legacy => self.terminal.switchScreenMode(.@"47", enabled),
            .alt_screen => self.terminal.switchScreenMode(.@"1047", enabled),
            .alt_screen_save_cursor_clear_enter => self.terminal.switchScreenMode(.@"1049", enabled),
            else => {},
        }
    }
};

export fn ghostty_vt_terminal_new(cols: u16, rows: u16) callconv(.c) ?*anyopaque {
    const alloc = std.heap.c_allocator;
    const handle = TerminalHandle.init(alloc, cols, rows) catch return null;
    return @ptrCast(handle);
}

export fn ghostty_vt_terminal_free(terminal_ptr: ?*anyopaque) callconv(.c) void {
    if (terminal_ptr == null) return;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    handle.deinit();
}

export fn ghostty_vt_terminal_set_default_colors(
    terminal_ptr: ?*anyopaque,
    fg_r: u8,
    fg_g: u8,
    fg_b: u8,
    bg_r: u8,
    bg_g: u8,
    bg_b: u8,
) callconv(.c) void {
    if (terminal_ptr == null) return;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    handle.default_fg = .{ .r = fg_r, .g = fg_g, .b = fg_b };
    handle.default_bg = .{ .r = bg_r, .g = bg_g, .b = bg_b };
}

export fn ghostty_vt_terminal_feed(
    terminal_ptr: ?*anyopaque,
    bytes: [*]const u8,
    len: usize,
) callconv(.c) c_int {
    if (terminal_ptr == null) return 1;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    var i: usize = 0;
    while (i < len) : (i += 1) {
        handle.stream.next(bytes[i]) catch return 2;
    }

    return 0;
}

export fn ghostty_vt_terminal_resize(
    terminal_ptr: ?*anyopaque,
    cols: u16,
    rows: u16,
) callconv(.c) c_int {
    if (terminal_ptr == null) return 1;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    handle.terminal.resize(
        handle.alloc,
        @as(terminal.size.CellCountInt, @intCast(cols)),
        @as(terminal.size.CellCountInt, @intCast(rows)),
    ) catch return 2;
    return 0;
}

export fn ghostty_vt_terminal_scroll_viewport(
    terminal_ptr: ?*anyopaque,
    delta_lines: i32,
) callconv(.c) c_int {
    if (terminal_ptr == null) return 1;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    handle.terminal.scrollViewport(.{ .delta = @as(isize, delta_lines) }) catch return 2;
    return 0;
}

export fn ghostty_vt_terminal_scroll_viewport_top(terminal_ptr: ?*anyopaque) callconv(.c) c_int {
    if (terminal_ptr == null) return 1;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    handle.terminal.scrollViewport(.top) catch return 2;
    return 0;
}

export fn ghostty_vt_terminal_scroll_viewport_bottom(terminal_ptr: ?*anyopaque) callconv(.c) c_int {
    if (terminal_ptr == null) return 1;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    handle.terminal.scrollViewport(.bottom) catch return 2;
    return 0;
}

export fn ghostty_vt_terminal_cursor_position(
    terminal_ptr: ?*anyopaque,
    col_out: ?*u16,
    row_out: ?*u16,
) callconv(.c) bool {
    if (terminal_ptr == null) return false;
    if (col_out == null or row_out == null) return false;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    col_out.?.* = @intCast(handle.terminal.screen.cursor.x + 1);
    row_out.?.* = @intCast(handle.terminal.screen.cursor.y + 1);
    return true;
}

const ghostty_vt_bytes_t = extern struct {
    ptr: ?[*]const u8,
    len: usize,
};

export fn ghostty_vt_bytes_free(bytes: ghostty_vt_bytes_t) callconv(.c) void {
    if (bytes.ptr == null or bytes.len == 0) return;
    std.heap.c_allocator.free(bytes.ptr.?[0..bytes.len]);
}

export fn ghostty_vt_terminal_dump_viewport(terminal_ptr: ?*anyopaque) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const alloc = std.heap.c_allocator;
    const slice = handle.terminal.screen.dumpStringAlloc(alloc, .{ .viewport = .{} }) catch {
        return .{ .ptr = null, .len = 0 };
    };

    return .{ .ptr = slice.ptr, .len = slice.len };
}

export fn ghostty_vt_terminal_dump_viewport_row(
    terminal_ptr: ?*anyopaque,
    row: u16,
) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = row } };
    const pin = handle.terminal.screen.pages.pin(pt) orelse return .{ .ptr = null, .len = 0 };

    const alloc = std.heap.c_allocator;
    var builder = std.ArrayList(u8).init(alloc);
    errdefer builder.deinit();

    handle.terminal.screen.pages.encodeUtf8(builder.writer(), .{
        .tl = pin,
        .br = pin,
        .unwrap = false,
    }) catch return .{ .ptr = null, .len = 0 };

    const slice = builder.toOwnedSlice() catch return .{ .ptr = null, .len = 0 };
    return .{ .ptr = slice.ptr, .len = slice.len };
}

const CellStyle = extern struct {
    fg_r: u8,
    fg_g: u8,
    fg_b: u8,
    bg_r: u8,
    bg_g: u8,
    bg_b: u8,
    flags: u8,
    underline_style: u8,
};

fn resolveStyle(
    handle: *TerminalHandle,
    pin: terminal.Pin,
    cell: *const terminal.Cell,
) CellStyle {
    const s = pin.style(cell);
    const default_fg = handle.default_fg;
    const default_bg = handle.default_bg;
    const palette = &handle.terminal.color_palette.colors;

    var fg = s.fg(.{ .default = default_fg, .palette = palette, .bold = null });
    var bg = s.bg(cell, palette) orelse default_bg;

    var flags: u8 = 0;
    if (s.flags.inverse) flags |= 0x01;
    if (s.flags.bold) flags |= 0x02;
    if (s.flags.italic) flags |= 0x04;
    if (s.flags.underline != .none) flags |= 0x08;
    if (s.flags.faint) flags |= 0x10;
    if (s.flags.invisible) flags |= 0x20;
    if (s.flags.strikethrough) flags |= 0x40;

    if (s.flags.inverse) {
        const tmp = fg;
        fg = bg;
        bg = tmp;
    }
    if (s.flags.invisible) {
        fg = bg;
    }

    return .{
        .fg_r = fg.r,
        .fg_g = fg.g,
        .fg_b = fg.b,
        .bg_r = bg.r,
        .bg_g = bg.g,
        .bg_b = bg.b,
        .flags = flags,
        .underline_style = @intFromEnum(s.flags.underline),
    };
}

export fn ghostty_vt_terminal_dump_viewport_row_cell_styles(
    terminal_ptr: ?*anyopaque,
    row: u16,
) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = row } };
    const pin = handle.terminal.screen.pages.pin(pt) orelse return .{ .ptr = null, .len = 0 };
    const cells = pin.cells(.all);

    const alloc = std.heap.c_allocator;
    var out = std.ArrayList(u8).init(alloc);
    errdefer out.deinit();

    out.ensureTotalCapacity(cells.len * @sizeOf(CellStyle)) catch return .{ .ptr = null, .len = 0 };

    for (cells) |*cell| {
        const rec = resolveStyle(handle, pin, cell);
        out.appendSlice(std.mem.asBytes(&rec)) catch return .{ .ptr = null, .len = 0 };
    }

    const slice = out.toOwnedSlice() catch return .{ .ptr = null, .len = 0 };
    return .{ .ptr = slice.ptr, .len = slice.len };
}

const StyleRun = extern struct {
    start_col: u16,
    end_col: u16,
    fg_r: u8,
    fg_g: u8,
    fg_b: u8,
    bg_r: u8,
    bg_g: u8,
    bg_b: u8,
    flags: u8,
    underline_style: u8,
};

export fn ghostty_vt_terminal_dump_viewport_row_style_runs(
    terminal_ptr: ?*anyopaque,
    row: u16,
) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = row } };
    const pin = handle.terminal.screen.pages.pin(pt) orelse return .{ .ptr = null, .len = 0 };
    const cells = pin.cells(.all);

    const alloc = std.heap.c_allocator;
    var out = std.ArrayList(u8).init(alloc);
    errdefer out.deinit();

    if (cells.len == 0) {
        const slice = out.toOwnedSlice() catch return .{ .ptr = null, .len = 0 };
        return .{ .ptr = slice.ptr, .len = slice.len };
    }

    var current_style = resolveStyle(handle, pin, &cells[0]);
    var run_start: u16 = 1;

    var col_idx: usize = 1;
    while (col_idx < cells.len) : (col_idx += 1) {
        const cell = &cells[col_idx];
        const new_style = resolveStyle(handle, pin, cell);

        const same = current_style.fg_r == new_style.fg_r and
            current_style.fg_g == new_style.fg_g and
            current_style.fg_b == new_style.fg_b and
            current_style.bg_r == new_style.bg_r and
            current_style.bg_g == new_style.bg_g and
            current_style.bg_b == new_style.bg_b and
            current_style.flags == new_style.flags and
            current_style.underline_style == new_style.underline_style;

        if (!same) {
            const rec = StyleRun{
                .start_col = run_start,
                .end_col = @intCast(col_idx),
                .fg_r = current_style.fg_r,
                .fg_g = current_style.fg_g,
                .fg_b = current_style.fg_b,
                .bg_r = current_style.bg_r,
                .bg_g = current_style.bg_g,
                .bg_b = current_style.bg_b,
                .flags = current_style.flags,
                .underline_style = current_style.underline_style,
            };
            out.appendSlice(std.mem.asBytes(&rec)) catch return .{ .ptr = null, .len = 0 };

            run_start = @intCast(col_idx + 1);
            current_style = new_style;
        }
    }

    const last = StyleRun{
        .start_col = run_start,
        .end_col = @intCast(cells.len),
        .fg_r = current_style.fg_r,
        .fg_g = current_style.fg_g,
        .fg_b = current_style.fg_b,
        .bg_r = current_style.bg_r,
        .bg_g = current_style.bg_g,
        .bg_b = current_style.bg_b,
        .flags = current_style.flags,
        .underline_style = current_style.underline_style,
    };
    out.appendSlice(std.mem.asBytes(&last)) catch return .{ .ptr = null, .len = 0 };

    const slice = out.toOwnedSlice() catch return .{ .ptr = null, .len = 0 };
    return .{ .ptr = slice.ptr, .len = slice.len };
}

export fn ghostty_vt_terminal_take_dirty_viewport_rows(
    terminal_ptr: ?*anyopaque,
    rows: u16,
) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null or rows == 0) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const alloc = std.heap.c_allocator;
    var out = std.ArrayList(u8).init(alloc);
    errdefer out.deinit();

    const dirty = handle.terminal.flags.dirty;
    const force_full_redraw = dirty.clear or dirty.palette or dirty.reverse_colors or dirty.preedit;
    if (force_full_redraw) {
        handle.terminal.flags.dirty.clear = false;
        handle.terminal.flags.dirty.palette = false;
        handle.terminal.flags.dirty.reverse_colors = false;
        handle.terminal.flags.dirty.preedit = false;
    }

    var y: u32 = 0;
    while (y < rows) : (y += 1) {
        const pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = y } };
        const pin = handle.terminal.screen.pages.pin(pt) orelse continue;
        if (!force_full_redraw and !pin.isDirty()) continue;

        const v: u16 = @intCast(y);
        out.append(@intCast(v & 0xFF)) catch return .{ .ptr = null, .len = 0 };
        out.append(@intCast((v >> 8) & 0xFF)) catch return .{ .ptr = null, .len = 0 };

        var set = pin.node.data.dirtyBitSet();
        set.unset(@intCast(pin.y));
    }

    const slice = out.toOwnedSlice() catch return .{ .ptr = null, .len = 0 };
    return .{ .ptr = slice.ptr, .len = slice.len };
}

fn pinScreenRow(pin: terminal.Pin) u32 {
    var y: u32 = @intCast(pin.y);
    var node_ = pin.node;
    while (node_.prev) |node| {
        y += @intCast(node.data.size.rows);
        node_ = node;
    }
    return y;
}

export fn ghostty_vt_terminal_take_viewport_scroll_delta(
    terminal_ptr: ?*anyopaque,
) callconv(.c) i32 {
    if (terminal_ptr == null) return 0;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const tl = handle.terminal.screen.pages.getTopLeft(.viewport);
    const current: u32 = pinScreenRow(tl);

    if (!handle.has_viewport_top_y_screen) {
        handle.viewport_top_y_screen = current;
        handle.has_viewport_top_y_screen = true;
        return 0;
    }

    const prev: u32 = handle.viewport_top_y_screen;
    handle.viewport_top_y_screen = current;

    const delta64: i64 = @as(i64, @intCast(current)) - @as(i64, @intCast(prev));
    if (delta64 > std.math.maxInt(i32)) return std.math.maxInt(i32);
    if (delta64 < std.math.minInt(i32)) return std.math.minInt(i32);
    return @intCast(delta64);
}

export fn ghostty_vt_terminal_hyperlink_at(
    terminal_ptr: ?*anyopaque,
    col: u16,
    row: u16,
) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null or col == 0 or row == 0) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const x: terminal.size.CellCountInt = @intCast(col - 1);
    const y: u32 = @intCast(row - 1);
    const pt: terminal.point.Point = .{ .viewport = .{ .x = x, .y = y } };
    const pin = handle.terminal.screen.pages.pin(pt) orelse return .{ .ptr = null, .len = 0 };
    const rac = pin.rowAndCell();
    if (!rac.cell.hyperlink) return .{ .ptr = null, .len = 0 };

    const id = pin.node.data.lookupHyperlink(rac.cell) orelse return .{ .ptr = null, .len = 0 };
    const entry = pin.node.data.hyperlink_set.get(pin.node.data.memory, id).*;
    const uri = entry.uri.offset.ptr(pin.node.data.memory)[0..entry.uri.len];

    const alloc = std.heap.c_allocator;
    const duped = alloc.dupe(u8, uri) catch return .{ .ptr = null, .len = 0 };
    return .{ .ptr = duped.ptr, .len = duped.len };
}

export fn ghostty_vt_encode_key_named(
    name_ptr: ?[*]const u8,
    name_len: usize,
    modifiers: u16,
) callconv(.c) ghostty_vt_bytes_t {
    if (name_ptr == null or name_len == 0) return .{ .ptr = null, .len = 0 };

    const name = name_ptr.?[0..name_len];

    const key_value: ghostty_input.Key = if (std.mem.eql(u8, name, "up"))
        .arrow_up
    else if (std.mem.eql(u8, name, "down"))
        .arrow_down
    else if (std.mem.eql(u8, name, "left"))
        .arrow_left
    else if (std.mem.eql(u8, name, "right"))
        .arrow_right
    else if (std.mem.eql(u8, name, "home"))
        .home
    else if (std.mem.eql(u8, name, "end"))
        .end
    else if (std.mem.eql(u8, name, "pageup") or std.mem.eql(u8, name, "page_up") or std.mem.eql(u8, name, "page-up"))
        .page_up
    else if (std.mem.eql(u8, name, "pagedown") or std.mem.eql(u8, name, "page_down") or std.mem.eql(u8, name, "page-down"))
        .page_down
    else if (std.mem.eql(u8, name, "insert"))
        .insert
    else if (std.mem.eql(u8, name, "delete"))
        .delete
    else if (std.mem.eql(u8, name, "backspace"))
        .backspace
    else if (std.mem.eql(u8, name, "enter"))
        .enter
    else if (std.mem.eql(u8, name, "tab"))
        .tab
    else if (std.mem.eql(u8, name, "escape"))
        .escape
    else if (name.len >= 2 and name[0] == 'f')
        parse_function_key(name[1..]) orelse return .{ .ptr = null, .len = 0 }
    else
        return .{ .ptr = null, .len = 0 };

    var mods: ghostty_input.Mods = .{};
    if ((modifiers & 0x0001) != 0) mods.shift = true;
    if ((modifiers & 0x0002) != 0) mods.ctrl = true;
    if ((modifiers & 0x0004) != 0) mods.alt = true;
    if ((modifiers & 0x0008) != 0) mods.super = true;

    const event: ghostty_input.KeyEvent = .{
        .action = .press,
        .key = key_value,
        .mods = mods,
    };

    const enc: ghostty_input.KeyEncoder = .{
        .event = event,
        .alt_esc_prefix = true,
    };

    var buf: [128]u8 = undefined;
    const encoded = enc.encode(buf[0..]) catch return .{ .ptr = null, .len = 0 };
    if (encoded.len == 0) return .{ .ptr = null, .len = 0 };

    const alloc = std.heap.c_allocator;
    const duped = alloc.dupe(u8, encoded) catch return .{ .ptr = null, .len = 0 };
    return .{ .ptr = duped.ptr, .len = duped.len };
}

fn parse_function_key(digits: []const u8) ?ghostty_input.Key {
    if (digits.len == 1) {
        return switch (digits[0]) {
            '1' => .f1,
            '2' => .f2,
            '3' => .f3,
            '4' => .f4,
            '5' => .f5,
            '6' => .f6,
            '7' => .f7,
            '8' => .f8,
            '9' => .f9,
            else => null,
        };
    }

    if (digits.len == 2 and digits[0] == '1') {
        return switch (digits[1]) {
            '0' => .f10,
            '1' => .f11,
            '2' => .f12,
            else => null,
        };
    }

    return null;
}

export fn ghostty_vt_terminal_scrollback_len(terminal_ptr: ?*anyopaque) callconv(.c) u32 {
    if (terminal_ptr == null) return 0;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const tl = handle.terminal.screen.pages.getTopLeft(.viewport);
    return pinScreenRow(tl);
}

export fn ghostty_vt_terminal_dump_scrollback_row(
    terminal_ptr: ?*anyopaque,
    index: u32,
) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const scrollback_len = ghostty_vt_terminal_scrollback_len(terminal_ptr);
    if (index >= scrollback_len) return .{ .ptr = null, .len = 0 };

    const screen_row: u32 = scrollback_len - 1 - index;

    const pt: terminal.point.Point = .{ .screen = .{ .x = 0, .y = screen_row } };
    const pin = handle.terminal.screen.pages.pin(pt) orelse return .{ .ptr = null, .len = 0 };

    const alloc = std.heap.c_allocator;
    var builder = std.ArrayList(u8).init(alloc);
    errdefer builder.deinit();

    handle.terminal.screen.pages.encodeUtf8(builder.writer(), .{
        .tl = pin,
        .br = pin,
        .unwrap = false,
    }) catch return .{ .ptr = null, .len = 0 };

    const slice = builder.toOwnedSlice() catch return .{ .ptr = null, .len = 0 };
    return .{ .ptr = slice.ptr, .len = slice.len };
}

export fn ghostty_vt_terminal_dump_scrollback_row_cell_styles(
    terminal_ptr: ?*anyopaque,
    index: u32,
) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const scrollback_len = ghostty_vt_terminal_scrollback_len(terminal_ptr);
    if (index >= scrollback_len) return .{ .ptr = null, .len = 0 };

    const screen_row: u32 = scrollback_len - 1 - index;

    const pt: terminal.point.Point = .{ .screen = .{ .x = 0, .y = screen_row } };
    const pin = handle.terminal.screen.pages.pin(pt) orelse return .{ .ptr = null, .len = 0 };
    const cells = pin.cells(.all);

    const alloc = std.heap.c_allocator;
    var out = std.ArrayList(u8).init(alloc);
    errdefer out.deinit();

    out.ensureTotalCapacity(cells.len * @sizeOf(CellStyle)) catch return .{ .ptr = null, .len = 0 };

    for (cells) |*cell| {
        const rec = resolveStyle(handle, pin, cell);
        out.appendSlice(std.mem.asBytes(&rec)) catch return .{ .ptr = null, .len = 0 };
    }

    const slice = out.toOwnedSlice() catch return .{ .ptr = null, .len = 0 };
    return .{ .ptr = slice.ptr, .len = slice.len };
}

export fn ghostty_vt_terminal_take_scrollback_delta(terminal_ptr: ?*anyopaque) callconv(.c) i32 {
    if (terminal_ptr == null) return 0;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const current = ghostty_vt_terminal_scrollback_len(terminal_ptr);

    if (!handle.has_viewport_top_y_screen) {
        handle.viewport_top_y_screen = current;
        handle.has_viewport_top_y_screen = true;
        return 0;
    }

    const prev: u32 = handle.viewport_top_y_screen;
    handle.viewport_top_y_screen = current;

    const delta64: i64 = @as(i64, @intCast(current)) - @as(i64, @intCast(prev));
    if (delta64 > std.math.maxInt(i32)) return std.math.maxInt(i32);
    if (delta64 < std.math.minInt(i32)) return std.math.minInt(i32);
    return @intCast(delta64);
}

const CellData = extern struct {
    char_bytes: [4]u8,
    char_len: u8,
    width: u8,
    fg_r: u8,
    fg_g: u8,
    fg_b: u8,
    bg_r: u8,
    bg_g: u8,
    bg_b: u8,
    flags: u8,
    underline_style: u8,
};

export fn ghostty_vt_terminal_get_cell_at(
    terminal_ptr: ?*anyopaque,
    row: u16,
    col: u16,
) callconv(.c) CellData {
    const empty: CellData = .{
        .char_bytes = .{ ' ', 0, 0, 0 },
        .char_len = 1,
        .width = 1,
        .fg_r = 0xFF,
        .fg_g = 0xFF,
        .fg_b = 0xFF,
        .bg_r = 0,
        .bg_g = 0,
        .bg_b = 0,
        .flags = 0,
        .underline_style = 0,
    };

    if (terminal_ptr == null) return empty;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const pt: terminal.point.Point = .{ .viewport = .{ .x = col, .y = row } };
    const pin = handle.terminal.screen.pages.pin(pt) orelse return empty;
    const rac = pin.rowAndCell();
    const cell = rac.cell;

    var char_bytes: [4]u8 = .{ ' ', 0, 0, 0 };
    var char_len: u8 = 1;
    var width: u8 = 1;

    if (cell.hasText()) {
        const cp = cell.codepoint();
        if (cp != 0) {
            char_len = std.unicode.utf8Encode(cp, &char_bytes) catch 1;
        }
        width = if (cell.wide == .wide) 2 else 1;
    }

    const style_rec = resolveStyle(handle, pin, cell);

    return .{
        .char_bytes = char_bytes,
        .char_len = char_len,
        .width = width,
        .fg_r = style_rec.fg_r,
        .fg_g = style_rec.fg_g,
        .fg_b = style_rec.fg_b,
        .bg_r = style_rec.bg_r,
        .bg_g = style_rec.bg_g,
        .bg_b = style_rec.bg_b,
        .flags = style_rec.flags,
        .underline_style = style_rec.underline_style,
    };
}

/// Returns a flat array of CellData for all cells in the specified row range.
/// Format: [row0_col0, row0_col1, ..., row0_colN, row1_col0, ...]
/// Total cells = (end_row - start_row) * cols
/// Caller must free with ghostty_vt_free_bytes.
export fn ghostty_vt_terminal_get_cells_batch(
    terminal_ptr: ?*anyopaque,
    start_row: u16,
    end_row: u16,
) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null or start_row >= end_row) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const cols = handle.terminal.screen.pages.cols;
    const rows = end_row - start_row;
    const total_cells = @as(usize, rows) * @as(usize, cols);

    const alloc = std.heap.c_allocator;
    const out = alloc.alloc(CellData, total_cells) catch return .{ .ptr = null, .len = 0 };
    errdefer alloc.free(out);

    const default_fg = handle.default_fg;
    const default_bg = handle.default_bg;
    const palette = &handle.terminal.color_palette.colors;

    var idx: usize = 0;
    var row: u16 = start_row;
    while (row < end_row) : (row += 1) {
        const row_pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = row } };
        const row_pin = handle.terminal.screen.pages.pin(row_pt);

        if (row_pin) |pin| {
            const cells = pin.cells(.all);
            for (cells) |*cell| {
                var char_bytes: [4]u8 = .{ ' ', 0, 0, 0 };
                var char_len: u8 = 1;
                var width: u8 = 1;

                if (cell.hasText()) {
                    const cp = cell.codepoint();
                    if (cp != 0) {
                        char_len = std.unicode.utf8Encode(cp, &char_bytes) catch 1;
                    }
                    width = if (cell.wide == .wide) 2 else 1;
                }

                // Use the row pin directly to get style - no need to re-pin for each cell
                const s = pin.style(cell);
                var fg = s.fg(.{ .default = default_fg, .palette = palette, .bold = null });
                var bg = s.bg(cell, palette) orelse default_bg;

                var flags: u8 = 0;
                if (s.flags.inverse) flags |= 0x01;
                if (s.flags.bold) flags |= 0x02;
                if (s.flags.italic) flags |= 0x04;
                if (s.flags.underline != .none) flags |= 0x08;
                if (s.flags.faint) flags |= 0x10;
                if (s.flags.invisible) flags |= 0x20;
                if (s.flags.strikethrough) flags |= 0x40;

                if (s.flags.inverse) {
                    const tmp = fg;
                    fg = bg;
                    bg = tmp;
                }
                if (s.flags.invisible) {
                    fg = bg;
                }

                out[idx] = .{
                    .char_bytes = char_bytes,
                    .char_len = char_len,
                    .width = width,
                    .fg_r = fg.r,
                    .fg_g = fg.g,
                    .fg_b = fg.b,
                    .bg_r = bg.r,
                    .bg_g = bg.g,
                    .bg_b = bg.b,
                    .flags = flags,
                    .underline_style = @intFromEnum(s.flags.underline),
                };
                idx += 1;
            }
            // Fill remaining columns if row has fewer cells
            while (idx < (@as(usize, row - start_row + 1) * @as(usize, cols))) : (idx += 1) {
                out[idx] = .{
                    .char_bytes = .{ ' ', 0, 0, 0 },
                    .char_len = 1,
                    .width = 1,
                    .fg_r = default_fg.r,
                    .fg_g = default_fg.g,
                    .fg_b = default_fg.b,
                    .bg_r = default_bg.r,
                    .bg_g = default_bg.g,
                    .bg_b = default_bg.b,
                    .flags = 0,
                    .underline_style = 0,
                };
            }
        } else {
            // Empty row - fill with spaces
            const row_end = @as(usize, row - start_row + 1) * @as(usize, cols);
            while (idx < row_end) : (idx += 1) {
                out[idx] = .{
                    .char_bytes = .{ ' ', 0, 0, 0 },
                    .char_len = 1,
                    .width = 1,
                    .fg_r = default_fg.r,
                    .fg_g = default_fg.g,
                    .fg_b = default_fg.b,
                    .bg_r = default_bg.r,
                    .bg_g = default_bg.g,
                    .bg_b = default_bg.b,
                    .flags = 0,
                    .underline_style = 0,
                };
            }
        }
    }

    return .{
        .ptr = @ptrCast(out.ptr),
        .len = total_cells * @sizeOf(CellData),
    };
}

export fn ghostty_vt_terminal_dump_viewport_row_combined(
    terminal_ptr: ?*anyopaque,
    row: u16,
) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = row } };
    const pin = handle.terminal.screen.pages.pin(pt) orelse return .{ .ptr = null, .len = 0 };
    const cells = pin.cells(.all);

    const alloc = std.heap.c_allocator;

    var text_builder = std.ArrayList(u8).init(alloc);
    defer text_builder.deinit();

    for (cells) |*cell| {
        if (cell.hasText()) {
            const cp = cell.codepoint();
            if (cp != 0) {
                var buf: [4]u8 = undefined;
                const len = std.unicode.utf8Encode(cp, &buf) catch continue;
                text_builder.appendSlice(buf[0..len]) catch return .{ .ptr = null, .len = 0 };
            }
        } else {
            text_builder.append(' ') catch return .{ .ptr = null, .len = 0 };
        }
    }

    const text_len: u32 = @intCast(text_builder.items.len);
    const text_padded_len = (text_len + 3) & ~@as(u32, 3);
    const styles_len = cells.len * @sizeOf(CellStyle);
    const total_len = 4 + text_padded_len + styles_len;

    var out = alloc.alloc(u8, total_len) catch return .{ .ptr = null, .len = 0 };
    errdefer alloc.free(out);

    out[0] = @intCast(text_len & 0xFF);
    out[1] = @intCast((text_len >> 8) & 0xFF);
    out[2] = @intCast((text_len >> 16) & 0xFF);
    out[3] = @intCast((text_len >> 24) & 0xFF);

    @memcpy(out[4 .. 4 + text_len], text_builder.items);

    for (4 + text_len..4 + text_padded_len) |i| {
        out[i] = 0;
    }

    var style_offset: usize = 4 + text_padded_len;
    for (cells) |*cell| {
        const rec = resolveStyle(handle, pin, cell);
        @memcpy(out[style_offset .. style_offset + @sizeOf(CellStyle)], std.mem.asBytes(&rec));
        style_offset += @sizeOf(CellStyle);
    }

    return .{ .ptr = out.ptr, .len = out.len };
}

export fn ghostty_vt_terminal_dump_viewport_rows_batch(
    terminal_ptr: ?*anyopaque,
    start_row: u16,
    end_row: u16,
) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null or start_row >= end_row) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const alloc = std.heap.c_allocator;
    var out = std.ArrayList(u8).init(alloc);
    errdefer out.deinit();

    // Pre-calculate capacity to avoid reallocations
    // Estimate: 2 bytes (row_count) + rows * (2 (text_len) + cols*1 (avg text) + 2 (cell_count) + cols*sizeof(CellStyle))
    const cols = handle.terminal.screen.pages.cols;
    const rows = end_row - start_row;
    const est_size = 2 + @as(usize, rows) * (4 + @as(usize, cols) * (1 + @sizeOf(CellStyle)));
    out.ensureTotalCapacity(est_size) catch return .{ .ptr = null, .len = 0 };

    const row_count: u16 = end_row - start_row;
    out.appendSlice(&std.mem.toBytes(row_count)) catch return .{ .ptr = null, .len = 0 };

    var row: u16 = start_row;
    while (row < end_row) : (row += 1) {
        const pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = row } };
        const pin = handle.terminal.screen.pages.pin(pt) orelse {
            // Empty row
            out.appendSlice(&std.mem.toBytes(@as(u16, 0))) catch return .{ .ptr = null, .len = 0 }; // text_len
            out.appendSlice(&std.mem.toBytes(@as(u16, 0))) catch return .{ .ptr = null, .len = 0 }; // cell_count
            continue;
        };
        const cells = pin.cells(.all);

        // Reserve space for text_len (u16)
        const text_len_idx = out.items.len;
        out.appendSlice(&.{ 0, 0 }) catch return .{ .ptr = null, .len = 0 };

        // Write text directly to out
        var text_len: usize = 0;
        for (cells) |*cell| {
            if (cell.hasText()) {
                const cp = cell.codepoint();
                if (cp != 0) {
                    var buf: [4]u8 = undefined;
                    const len = std.unicode.utf8Encode(cp, &buf) catch continue;
                    out.appendSlice(buf[0..len]) catch return .{ .ptr = null, .len = 0 };
                    text_len += len;
                }
            } else {
                out.append(' ') catch return .{ .ptr = null, .len = 0 };
                text_len += 1;
            }
        }

        // Update text_len
        const final_text_len: u16 = @intCast(@min(text_len, 65535));
        const len_bytes = std.mem.toBytes(final_text_len);
        out.items[text_len_idx] = len_bytes[0];
        out.items[text_len_idx + 1] = len_bytes[1];

        // Write cell count
        const cell_count: u16 = @intCast(cells.len);
        out.appendSlice(&std.mem.toBytes(cell_count)) catch return .{ .ptr = null, .len = 0 };

        // Write styles
        for (cells) |*cell| {
            const rec = resolveStyle(handle, pin, cell);
            out.appendSlice(std.mem.asBytes(&rec)) catch return .{ .ptr = null, .len = 0 };
        }
    }

    const slice = out.toOwnedSlice() catch return .{ .ptr = null, .len = 0 };
    return .{ .ptr = slice.ptr, .len = slice.len };
}

export fn ghostty_vt_terminal_get_size(
    terminal_ptr: ?*anyopaque,
    cols_out: ?*u16,
    rows_out: ?*u16,
) callconv(.c) bool {
    if (terminal_ptr == null) return false;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    if (cols_out) |c| c.* = @intCast(handle.terminal.screen.pages.cols);
    if (rows_out) |r| r.* = @intCast(handle.terminal.screen.pages.rows);
    return true;
}

export fn ghostty_vt_terminal_is_alt_screen(terminal_ptr: ?*anyopaque) callconv(.c) bool {
    if (terminal_ptr == null) return false;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    return handle.terminal.modes.get(.alt_screen) or
        handle.terminal.modes.get(.alt_screen_legacy) or
        handle.terminal.modes.get(.alt_screen_save_cursor_clear_enter);
}

export fn ghostty_simd_decode_utf8_until_control_seq(
    input: [*]const u8,
    count: usize,
    output: [*]u32,
    output_count: *usize,
) callconv(.c) usize {
    var i: usize = 0;
    var out_i: usize = 0;

    // SIMD Fast Path for ASCII
    const vec_len = 16;
    const Vector = @Vector(vec_len, u8);

    while (i + vec_len <= count) {
        const chunk: Vector = input[i..][0..vec_len].*;

        // Check for non-ASCII (>= 0x80) or ESC (0x1B)
        const is_ascii = @reduce(.And, chunk < @as(Vector, @splat(0x80)));
        const has_esc = @reduce(.Or, chunk == @as(Vector, @splat(0x1B)));

        if (is_ascii and !has_esc) {
            // Fast path: all ASCII, no ESC
            // Expand u8 -> u32 and store
            const v_u16 = @as(@Vector(vec_len, u16), chunk);
            const v_u32 = @as(@Vector(vec_len, u32), v_u16);
            output[out_i..][0..vec_len].* = v_u32;

            i += vec_len;
            out_i += vec_len;
        } else {
            // Found non-ASCII or ESC, break to scalar loop
            break;
        }
    }

    // Scalar fallback
    while (i < count) {
        if (input[i] == 0x1B) break;

        const b0 = input[i];
        var cp: u32 = 0xFFFD;
        var need: usize = 1;

        if (b0 < 0x80) {
            cp = b0;
            need = 1;
        } else if (b0 & 0xE0 == 0xC0) {
            need = 2;
            if (i + need > count) break;
            const b1 = input[i + 1];
            if (b1 & 0xC0 != 0x80) {
                cp = 0xFFFD;
                need = 1;
            } else {
                cp = ((@as(u32, b0 & 0x1F)) << 6) | (@as(u32, b1 & 0x3F));
            }
        } else if (b0 & 0xF0 == 0xE0) {
            need = 3;
            if (i + need > count) break;
            const b1 = input[i + 1];
            const b2 = input[i + 2];
            if (b1 & 0xC0 != 0x80 or b2 & 0xC0 != 0x80) {
                cp = 0xFFFD;
                need = 1;
            } else {
                cp = ((@as(u32, b0 & 0x0F)) << 12) |
                    ((@as(u32, b1 & 0x3F)) << 6) |
                    (@as(u32, b2 & 0x3F));
            }
        } else if (b0 & 0xF8 == 0xF0) {
            need = 4;
            if (i + need > count) break;
            const b1 = input[i + 1];
            const b2 = input[i + 2];
            const b3 = input[i + 3];
            if (b1 & 0xC0 != 0x80 or b2 & 0xC0 != 0x80 or b3 & 0xC0 != 0x80) {
                cp = 0xFFFD;
                need = 1;
            } else {
                cp = ((@as(u32, b0 & 0x07)) << 18) |
                    ((@as(u32, b1 & 0x3F)) << 12) |
                    ((@as(u32, b2 & 0x3F)) << 6) |
                    (@as(u32, b3 & 0x3F));
            }
        } else {
            cp = 0xFFFD;
            need = 1;
        }

        output[out_i] = cp;
        out_i += 1;
        i += need;
    }

    output_count.* = out_i;
    return i;
}

// ============================================================
// Kitty Graphics Protocol FFI
// ============================================================

const build_options = @import("terminal_options");

const KittyPlacementInfo = extern struct {
    image_id: u32,
    placement_id: u32,
    screen_row: u16,
    screen_col: u16,
    source_x: u32,
    source_y: u32,
    source_width: u32,
    source_height: u32,
    display_columns: u32,
    display_rows: u32,
    pixel_width: u32,
    pixel_height: u32,
    z_index: i32,
    is_virtual: bool,
};

export fn ghostty_vt_terminal_kitty_placements_count(
    terminal_ptr: ?*anyopaque,
) callconv(.c) u32 {
    if (comptime !build_options.kitty_graphics) return 0;
    if (terminal_ptr == null) return 0;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    const storage = &handle.terminal.screen.kitty_images;
    return @intCast(storage.placements.count());
}

export fn ghostty_vt_terminal_get_kitty_placements(
    terminal_ptr: ?*anyopaque,
) callconv(.c) ghostty_vt_bytes_t {
    if (comptime !build_options.kitty_graphics) return .{ .ptr = null, .len = 0 };
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    const storage = &handle.terminal.screen.kitty_images;

    const count = storage.placements.count();
    if (count == 0) return .{ .ptr = null, .len = 0 };

    const alloc = std.heap.c_allocator;
    const buf = alloc.alloc(KittyPlacementInfo, count) catch return .{ .ptr = null, .len = 0 };

    var i: usize = 0;
    var it = storage.placements.iterator();
    while (it.next()) |entry| {
        const key = entry.key_ptr.*;
        const placement = entry.value_ptr.*;

        // Get screen position from pin
        var row: u16 = 0;
        var col: u16 = 0;
        var is_virtual = false;

        switch (placement.location) {
            .pin => |pin| {
                // Convert pin to viewport coordinates
                if (handle.terminal.screen.pages.pointFromPin(.viewport, pin.*)) |pt| {
                    row = @intCast(pt.viewport.y);
                    col = @intCast(pt.viewport.x);
                } else {
                    // Pin is not visible in viewport, skip
                    continue;
                }
            },
            .virtual => {
                is_virtual = true;
            },
        }

        // Get image dimensions
        var pixel_width: u32 = 0;
        var pixel_height: u32 = 0;
        if (storage.images.get(key.image_id)) |image| {
            pixel_width = image.width;
            pixel_height = image.height;
        }

        buf[i] = .{
            .image_id = key.image_id,
            .placement_id = key.placement_id.id,
            .screen_row = row,
            .screen_col = col,
            .source_x = placement.source_x,
            .source_y = placement.source_y,
            .source_width = placement.source_width,
            .source_height = placement.source_height,
            .display_columns = placement.columns,
            .display_rows = placement.rows,
            .pixel_width = pixel_width,
            .pixel_height = pixel_height,
            .z_index = placement.z,
            .is_virtual = is_virtual,
        };
        i += 1;
    }

    if (i == 0) {
        alloc.free(buf);
        return .{ .ptr = null, .len = 0 };
    }

    return .{
        .ptr = @ptrCast(buf.ptr),
        .len = i * @sizeOf(KittyPlacementInfo),
    };
}

export fn ghostty_vt_terminal_get_kitty_image_data(
    terminal_ptr: ?*anyopaque,
    image_id: u32,
) callconv(.c) ghostty_vt_bytes_t {
    if (comptime !build_options.kitty_graphics) return .{ .ptr = null, .len = 0 };
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    const storage = &handle.terminal.screen.kitty_images;

    const image = storage.images.get(image_id) orelse return .{ .ptr = null, .len = 0 };
    if (image.data.len == 0) return .{ .ptr = null, .len = 0 };

    const alloc = std.heap.c_allocator;
    const copy = alloc.alloc(u8, image.data.len) catch return .{ .ptr = null, .len = 0 };
    @memcpy(copy, image.data);

    return .{
        .ptr = copy.ptr,
        .len = image.data.len,
    };
}

export fn ghostty_vt_terminal_kitty_graphics_dirty(
    terminal_ptr: ?*anyopaque,
) callconv(.c) bool {
    if (comptime !build_options.kitty_graphics) return false;
    if (terminal_ptr == null) return false;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    return handle.terminal.screen.kitty_images.dirty;
}

export fn ghostty_vt_terminal_kitty_graphics_clear_dirty(
    terminal_ptr: ?*anyopaque,
) callconv(.c) void {
    if (comptime !build_options.kitty_graphics) return;
    if (terminal_ptr == null) return;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    handle.terminal.screen.kitty_images.dirty = false;
}
