const std = @import("std");
const terminal = @import("ghostty_src/terminal/main.zig");

const Allocator = std.mem.Allocator;

/// A handler that wraps ReadonlyHandler but also captures window_title events.
const TitleCapturingHandler = struct {
    inner: terminal.ReadonlyHandler,
    handle: *TerminalHandle,

    pub fn init(t: *terminal.Terminal, handle: *TerminalHandle) TitleCapturingHandler {
        return .{
            .inner = terminal.ReadonlyHandler.init(t),
            .handle = handle,
        };
    }

    pub fn deinit(self: *TitleCapturingHandler) void {
        self.inner.deinit();
    }

    pub fn vt(
        self: *TitleCapturingHandler,
        comptime action: terminal.StreamAction.Tag,
        value: terminal.StreamAction.Value(action),
    ) !void {
        if (action == .window_title) {
            // Capture the title into TerminalHandle storage
            const title_slice = value.title;
            const alloc = std.heap.c_allocator;
            // Free previous title if any
            if (self.handle.last_title) |old| {
                alloc.free(old);
            }
            // Allocate and copy the new title
            const new_title = alloc.alloc(u8, title_slice.len) catch {
                self.handle.last_title = null;
                return;
            };
            @memcpy(new_title, title_slice);
            self.handle.last_title = new_title;
            return;
        }
        if (action == .report_pwd) {
            // Capture the pwd (OSC 7) into TerminalHandle storage
            const url_slice = value.url;
            const alloc = std.heap.c_allocator;
            // Free previous pwd if any
            if (self.handle.last_pwd) |old| {
                alloc.free(old);
            }
            // Allocate and copy the new pwd URL
            const new_pwd = alloc.alloc(u8, url_slice.len) catch {
                self.handle.last_pwd = null;
                return;
            };
            @memcpy(new_pwd, url_slice);
            self.handle.last_pwd = new_pwd;
            return;
        }
        // Delegate everything else to the original ReadonlyHandler
        try self.inner.vt(action, value);
    }
};

const TitleCapturingStream = terminal.Stream(*TitleCapturingHandler);

const TerminalHandle = struct {
    alloc: Allocator,
    terminal: terminal.Terminal,
    stream: TitleCapturingStream,
    title_handler: TitleCapturingHandler,
    default_fg: terminal.color.RGB,
    default_bg: terminal.color.RGB,
    viewport_top_y_screen: u32,
    has_viewport_top_y_screen: bool,
    // Track scrollback changes
    prev_scrollback_len: u32,
    scrollback_delta: i32,
    // Persisted window title from OSC 0/2
    last_title: ?[]u8,
    // Persisted pwd from OSC 7
    last_pwd: ?[]u8,

    fn init(alloc: Allocator, cols: u16, rows: u16) !*TerminalHandle {
        const handle = try alloc.create(TerminalHandle);
        errdefer alloc.destroy(handle);

        var t = try terminal.Terminal.init(alloc, .{
            .cols = cols,
            .rows = rows,
        });
        errdefer t.deinit(alloc);

        handle.* = .{
            .alloc = alloc,
            .terminal = t,
            .stream = undefined,
            .title_handler = undefined,
            .default_fg = .{ .r = 0xFF, .g = 0xFF, .b = 0xFF },
            .default_bg = .{ .r = 0x00, .g = 0x00, .b = 0x00 },
            .viewport_top_y_screen = 0,
            .has_viewport_top_y_screen = true,
            .prev_scrollback_len = 0,
            .scrollback_delta = 0,
            .last_title = null,
            .last_pwd = null,
        };
        handle.title_handler = TitleCapturingHandler.init(&handle.terminal, handle);
        handle.stream = TitleCapturingStream.initAlloc(alloc, &handle.title_handler);
        return handle;
    }

    fn deinit(self: *TerminalHandle) void {
        self.stream.deinit();
        self.terminal.deinit(self.alloc);
        // Free stored title
        if (self.last_title) |title| {
            std.heap.c_allocator.free(title);
        }
        // Free stored pwd
        if (self.last_pwd) |pwd| {
            std.heap.c_allocator.free(pwd);
        }
        self.alloc.destroy(self);
    }

    fn getScrollbackLen(self: *TerminalHandle) u32 {
        const tl = self.terminal.screens.active.pages.getTopLeft(.viewport);
        return pinScreenRow(tl);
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

    // Track scrollback before processing
    const prev_len = handle.prev_scrollback_len;

    handle.stream.nextSlice(bytes[0..len]) catch return 2;

    // Calculate scrollback delta after processing
    const new_len = handle.getScrollbackLen();
    if (new_len > prev_len) {
        handle.scrollback_delta += @as(i32, @intCast(new_len - prev_len));
    }
    handle.prev_scrollback_len = new_len;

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

    col_out.?.* = @intCast(handle.terminal.screens.active.cursor.x + 1);
    row_out.?.* = @intCast(handle.terminal.screens.active.cursor.y + 1);
    return true;
}

const ghostty_vt_bytes_t = extern struct {
    ptr: ?[*]const u8,
    len: usize,
};

export fn ghostty_vt_bytes_free(bytes: ghostty_vt_bytes_t) callconv(.c) void {
    if (bytes.ptr == null or bytes.len == 0) return;
    const ptr: [*]u8 = @ptrCast(@constCast(bytes.ptr.?));
    std.heap.c_allocator.free(ptr[0..bytes.len]);
}

export fn ghostty_vt_cells_free(bytes: ghostty_vt_bytes_t) callconv(.c) void {
    if (bytes.ptr == null or bytes.len == 0) return;
    const cell_size = @sizeOf(CellData);
    const num_cells = bytes.len / cell_size;
    const ptr: [*]CellData = @ptrCast(@alignCast(@constCast(bytes.ptr.?)));
    std.heap.c_allocator.free(ptr[0..num_cells]);
}

export fn ghostty_vt_terminal_dump_viewport(terminal_ptr: ?*anyopaque) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const alloc = std.heap.c_allocator;
    const slice = handle.terminal.screens.active.dumpStringAlloc(alloc, .{ .viewport = .{} }) catch {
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

    const alloc = std.heap.c_allocator;

    // Get the pin for the start of the row
    const tl_pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = row } };
    const tl_pin = handle.terminal.screens.active.pages.pin(tl_pt) orelse return .{ .ptr = null, .len = 0 };

    // Get the pin for the end of the row (same row, last column)
    const cols = handle.terminal.cols;
    const br_pt: terminal.point.Point = .{ .viewport = .{ .x = if (cols > 0) cols - 1 else 0, .y = row } };
    const br_pin = handle.terminal.screens.active.pages.pin(br_pt) orelse return .{ .ptr = null, .len = 0 };

    // Use the new std.Io.Writer.Allocating API
    var builder: std.Io.Writer.Allocating = .init(alloc);

    handle.terminal.screens.active.dumpString(&builder.writer, .{
        .tl = tl_pin,
        .br = br_pin,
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
    // Color type flags (same as CellData.color_flags):
    // bit 0: fg is default (1) or not (0)
    // bit 1: bg is default (1) or not (0)
    // bit 2: fg is palette index (1) or RGB (0) - if not default
    // bit 3: bg is palette index (1) or RGB (0) - if not default
    color_flags: u8,
    fg_palette_idx: u8,
    bg_palette_idx: u8,
};

const StyleResult = struct {
    fg_r: u8,
    fg_g: u8,
    fg_b: u8,
    bg_r: u8,
    bg_g: u8,
    bg_b: u8,
    flags: u8,
    color_flags: u8,
    fg_palette_idx: u8,
    bg_palette_idx: u8,
};

fn resolveStyle(
    handle: *TerminalHandle,
    pin: terminal.Pin,
    cell: *const terminal.Cell,
) StyleResult {
    const s = pin.style(cell);
    const default_fg = handle.default_fg;
    const default_bg = handle.default_bg;
    const palette = &handle.terminal.colors.palette.current;

    var fg = s.fg(.{ .default = default_fg, .palette = palette, .bold = null });
    var bg = s.bg(cell, palette) orelse default_bg;

    // Track original color types before inverse/invisible transformations.
    // BCE (Background Color Erase): ghostty stores the bg color inline in
    // cell.content (content_tag = .bg_color_palette/.bg_color_rgb) rather than
    // in the cell's style_id. s.bg() already handles this, but we must also
    // check cell.content_tag for the is_default/is_palette flags.
    var color_flags: u8 = 0;
    const cell_has_inline_bg = cell.content_tag == .bg_color_palette or cell.content_tag == .bg_color_rgb;
    const fg_is_default = s.fg_color == .none;
    const bg_is_default = if (cell_has_inline_bg) false else (s.bg_color == .none);
    const fg_is_palette = s.fg_color == .palette;
    const bg_is_palette = if (cell.content_tag == .bg_color_palette) true else (s.bg_color == .palette);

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
        // Swap color type flags too
        if (bg_is_default) color_flags |= 0x01; // fg becomes default
        if (fg_is_default) color_flags |= 0x02; // bg becomes default
        if (bg_is_palette) color_flags |= 0x04; // fg becomes palette
        if (fg_is_palette) color_flags |= 0x08; // bg becomes palette
    } else {
        if (fg_is_default) color_flags |= 0x01;
        if (bg_is_default) color_flags |= 0x02;
        if (fg_is_palette) color_flags |= 0x04;
        if (bg_is_palette) color_flags |= 0x08;
    }

    // Extract palette indices — also check cell inline bg for BCE
    var fg_palette_idx: u8 = if (s.fg_color == .palette) s.fg_color.palette else 0;
    var bg_palette_idx: u8 = if (cell.content_tag == .bg_color_palette) cell.content.color_palette else if (s.bg_color == .palette) s.bg_color.palette else 0;

    if (s.flags.inverse) {
        const tmp_idx = fg_palette_idx;
        fg_palette_idx = bg_palette_idx;
        bg_palette_idx = tmp_idx;
    }

    if (s.flags.invisible) {
        fg = bg;
        fg_palette_idx = bg_palette_idx;
        // fg inherits bg's color type
        color_flags = (color_flags & 0xF0) | ((color_flags >> 1) & 0x01) | ((color_flags >> 1) & 0x04);
    }

    // Pack underline style into bits 4-6 of color_flags
    // 0=none, 1=single, 2=double, 3=curly, 4=dotted, 5=dashed
    color_flags |= @as(u8, @intFromEnum(s.flags.underline)) << 4;

    return .{
        .fg_r = fg.r,
        .fg_g = fg.g,
        .fg_b = fg.b,
        .bg_r = bg.r,
        .bg_g = bg.g,
        .bg_b = bg.b,
        .flags = flags,
        .color_flags = color_flags,
        .fg_palette_idx = fg_palette_idx,
        .bg_palette_idx = bg_palette_idx,
    };
}

export fn ghostty_vt_terminal_get_size(
    terminal_ptr: ?*anyopaque,
    cols_out: ?*u16,
    rows_out: ?*u16,
) callconv(.c) bool {
    if (terminal_ptr == null) return false;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    if (cols_out) |c| c.* = @intCast(handle.terminal.cols);
    if (rows_out) |r| r.* = @intCast(handle.terminal.rows);
    return true;
}

export fn ghostty_vt_terminal_is_alt_screen(terminal_ptr: ?*anyopaque) callconv(.c) bool {
    if (terminal_ptr == null) return false;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    return handle.terminal.modes.get(.alt_screen) or
        handle.terminal.modes.get(.alt_screen_legacy) or
        handle.terminal.modes.get(.alt_screen_save_cursor_clear_enter);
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
    // Color type flags:
    // bit 0: fg is default (1) or not (0)
    // bit 1: bg is default (1) or not (0)
    // bit 2: fg is palette index (1) or RGB (0) - if not default
    // bit 3: bg is palette index (1) or RGB (0) - if not default
    // bits 4-7: reserved
    color_flags: u8,
    fg_palette_idx: u8,
    bg_palette_idx: u8,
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
        .color_flags = 0x03, // fg and bg are default
        .fg_palette_idx = 0,
        .bg_palette_idx = 0,
    };

    if (terminal_ptr == null) return empty;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const pt: terminal.point.Point = .{ .viewport = .{ .x = col, .y = row } };
    const pin = handle.terminal.screens.active.pages.pin(pt) orelse return empty;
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
        .color_flags = style_rec.color_flags,
        .fg_palette_idx = style_rec.fg_palette_idx,
        .bg_palette_idx = style_rec.bg_palette_idx,
    };
}

export fn ghostty_vt_terminal_get_cells_batch(
    terminal_ptr: ?*anyopaque,
    start_row: u16,
    end_row: u16,
) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null or start_row >= end_row) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const cols = handle.terminal.cols;
    const rows = end_row - start_row;
    const total_cells = @as(usize, rows) * @as(usize, cols);

    const alloc = std.heap.c_allocator;
    const out = alloc.alloc(CellData, total_cells) catch return .{ .ptr = null, .len = 0 };
    errdefer alloc.free(out);

    const default_fg = handle.default_fg;
    const default_bg = handle.default_bg;
    const palette = &handle.terminal.colors.palette.current;

    var idx: usize = 0;
    var row: u16 = start_row;
    while (row < end_row) : (row += 1) {
        const row_pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = row } };
        const row_pin = handle.terminal.screens.active.pages.pin(row_pt);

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

                const s = pin.style(cell);
                var fg = s.fg(.{ .default = default_fg, .palette = palette, .bold = null });
                var bg = s.bg(cell, palette) orelse default_bg;

                // Track original color types (BCE: check cell inline bg too)
                var color_flags: u8 = 0;
                const cell_has_inline_bg = cell.content_tag == .bg_color_palette or cell.content_tag == .bg_color_rgb;
                const fg_is_default = s.fg_color == .none;
                const bg_is_default = if (cell_has_inline_bg) false else (s.bg_color == .none);
                const fg_is_palette = s.fg_color == .palette;
                const bg_is_palette = if (cell.content_tag == .bg_color_palette) true else (s.bg_color == .palette);

                // Extract palette indices (BCE: check cell inline bg too)
                var fg_pidx: u8 = if (s.fg_color == .palette) s.fg_color.palette else 0;
                var bg_pidx: u8 = if (cell.content_tag == .bg_color_palette) cell.content.color_palette else if (s.bg_color == .palette) s.bg_color.palette else 0;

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
                    const tmp_idx = fg_pidx;
                    fg_pidx = bg_pidx;
                    bg_pidx = tmp_idx;
                    // Swap color type flags
                    if (bg_is_default) color_flags |= 0x01;
                    if (fg_is_default) color_flags |= 0x02;
                    if (bg_is_palette) color_flags |= 0x04;
                    if (fg_is_palette) color_flags |= 0x08;
                } else {
                    if (fg_is_default) color_flags |= 0x01;
                    if (bg_is_default) color_flags |= 0x02;
                    if (fg_is_palette) color_flags |= 0x04;
                    if (bg_is_palette) color_flags |= 0x08;
                }

                if (s.flags.invisible) {
                    fg = bg;
                    fg_pidx = bg_pidx;
                    color_flags = (color_flags & 0xF0) | ((color_flags >> 1) & 0x01) | ((color_flags >> 1) & 0x04);
                }

                // Pack underline style into bits 4-6 of color_flags
                color_flags |= @as(u8, @intFromEnum(s.flags.underline)) << 4;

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
                    .color_flags = color_flags,
                    .fg_palette_idx = fg_pidx,
                    .bg_palette_idx = bg_pidx,
                };
                idx += 1;
            }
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
                    .color_flags = 0x03, // fg and bg are default
                    .fg_palette_idx = 0,
                    .bg_palette_idx = 0,
                };
            }
        } else {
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
                    .color_flags = 0x03, // fg and bg are default
                    .fg_palette_idx = 0,
                    .bg_palette_idx = 0,
                };
            }
        }
    }

    return .{
        .ptr = @ptrCast(out.ptr),
        .len = total_cells * @sizeOf(CellData),
    };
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

export fn ghostty_vt_terminal_scrollback_len(terminal_ptr: ?*anyopaque) callconv(.c) u32 {
    if (terminal_ptr == null) return 0;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const tl = handle.terminal.screens.active.pages.getTopLeft(.viewport);
    return pinScreenRow(tl);
}

// ============================================================
// Additional functions required by Rust bindings
// ============================================================

export fn ghostty_vt_terminal_dump_viewport_row_cell_styles(
    terminal_ptr: ?*anyopaque,
    row: u16,
) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const cols = handle.terminal.cols;
    const alloc = std.heap.c_allocator;

    const out = alloc.alloc(CellStyle, cols) catch return .{ .ptr = null, .len = 0 };
    errdefer alloc.free(out);

    const default_fg = handle.default_fg;
    const default_bg = handle.default_bg;

    const row_pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = row } };
    const row_pin = handle.terminal.screens.active.pages.pin(row_pt);

    if (row_pin) |pin| {
        const cells = pin.cells(.all);
        var idx: usize = 0;
        for (cells) |*cell| {
            if (idx >= cols) break;
            const style_rec = resolveStyle(handle, pin, cell);

            out[idx] = .{
                .fg_r = style_rec.fg_r,
                .fg_g = style_rec.fg_g,
                .fg_b = style_rec.fg_b,
                .bg_r = style_rec.bg_r,
                .bg_g = style_rec.bg_g,
                .bg_b = style_rec.bg_b,
                .flags = style_rec.flags,
                .color_flags = style_rec.color_flags,
                .fg_palette_idx = style_rec.fg_palette_idx,
                .bg_palette_idx = style_rec.bg_palette_idx,
            };
            idx += 1;
        }
        // Fill remaining cells with defaults
        while (idx < cols) : (idx += 1) {
            out[idx] = .{
                .fg_r = default_fg.r,
                .fg_g = default_fg.g,
                .fg_b = default_fg.b,
                .bg_r = default_bg.r,
                .bg_g = default_bg.g,
                .bg_b = default_bg.b,
                .flags = 0,
                .color_flags = 0x03,
                .fg_palette_idx = 0,
                .bg_palette_idx = 0,
            };
        }
    } else {
        // Fill with defaults
        for (out) |*cell| {
            cell.* = .{
                .fg_r = default_fg.r,
                .fg_g = default_fg.g,
                .fg_b = default_fg.b,
                .bg_r = default_bg.r,
                .bg_g = default_bg.g,
                .bg_b = default_bg.b,
                .flags = 0,
                .color_flags = 0x03,
                .fg_palette_idx = 0,
                .bg_palette_idx = 0,
            };
        }
    }

    return .{
        .ptr = @ptrCast(out.ptr),
        .len = cols * @sizeOf(CellStyle),
    };
}

export fn ghostty_vt_terminal_dump_viewport_row_style_runs(
    terminal_ptr: ?*anyopaque,
    row: u16,
) callconv(.c) ghostty_vt_bytes_t {
    // Style runs are an optimization - return empty for now
    // The Rust side will fall back to cell styles
    _ = terminal_ptr;
    _ = row;
    return .{ .ptr = null, .len = 0 };
}

export fn ghostty_vt_terminal_take_dirty_viewport_rows(
    terminal_ptr: ?*anyopaque,
    rows: u16,
) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const alloc = std.heap.c_allocator;
    var dirty_rows = std.ArrayList(u16).initCapacity(alloc, rows) catch return .{ .ptr = null, .len = 0 };
    defer dirty_rows.deinit(alloc);

    var row: u16 = 0;
    while (row < rows) : (row += 1) {
        const pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = row } };
        const pin = handle.terminal.screens.active.pages.pin(pt) orelse continue;
        const rac = pin.rowAndCell();
        if (rac.row.dirty) {
            dirty_rows.append(alloc, row) catch continue;
        }
    }

    if (dirty_rows.items.len == 0) {
        return .{ .ptr = null, .len = 0 };
    }

    const out = alloc.alloc(u16, dirty_rows.items.len) catch return .{ .ptr = null, .len = 0 };
    @memcpy(out, dirty_rows.items);

    // Don't clear dirty flags here - let clear_damage do it
    return .{
        .ptr = @ptrCast(out.ptr),
        .len = dirty_rows.items.len * @sizeOf(u16),
    };
}

export fn ghostty_vt_terminal_clear_damage(terminal_ptr: ?*anyopaque, rows: u16) callconv(.c) void {
    if (terminal_ptr == null) return;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    
    // Clear dirty flags on all rows
    var row: u16 = 0;
    while (row < rows) : (row += 1) {
        const pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = row } };
        const pin = handle.terminal.screens.active.pages.pin(pt) orelse continue;
        const rac = pin.rowAndCell();
        rac.row.dirty = false;
    }
}

export fn ghostty_vt_terminal_take_viewport_scroll_delta(terminal_ptr: ?*anyopaque) callconv(.c) i32 {
    if (terminal_ptr == null) return 0;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    
    const delta = handle.scrollback_delta;
    handle.scrollback_delta = 0;
    return delta;
}

export fn ghostty_vt_terminal_hyperlink_at(
    terminal_ptr: ?*anyopaque,
    col: u16,
    row: u16,
) callconv(.c) ghostty_vt_bytes_t {
    // Hyperlink extraction not implemented yet
    _ = terminal_ptr;
    _ = col;
    _ = row;
    return .{ .ptr = null, .len = 0 };
}

export fn ghostty_vt_terminal_get_title(terminal_ptr: ?*anyopaque) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const title = handle.last_title orelse return .{ .ptr = null, .len = 0 };
    if (title.len == 0) return .{ .ptr = null, .len = 0 };

    const alloc = std.heap.c_allocator;
    const out = alloc.alloc(u8, title.len) catch return .{ .ptr = null, .len = 0 };
    @memcpy(out, title);

    return .{ .ptr = out.ptr, .len = out.len };
}

export fn ghostty_vt_terminal_get_pwd(terminal_ptr: ?*anyopaque) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const pwd = handle.last_pwd orelse return .{ .ptr = null, .len = 0 };
    if (pwd.len == 0) return .{ .ptr = null, .len = 0 };

    const alloc = std.heap.c_allocator;
    const out = alloc.alloc(u8, pwd.len) catch return .{ .ptr = null, .len = 0 };
    @memcpy(out, pwd);

    return .{ .ptr = out.ptr, .len = out.len };
}

export fn ghostty_vt_encode_key_named(
    name: [*]const u8,
    name_len: usize,
    modifiers: u16,
) callconv(.c) ghostty_vt_bytes_t {
    const alloc = std.heap.c_allocator;
    const name_slice = name[0..name_len];
    
    // Basic key sequences without modifiers
    const sequence = if (std.mem.eql(u8, name_slice, "enter"))
        "\r"
    else if (std.mem.eql(u8, name_slice, "tab"))
        "\t"
    else if (std.mem.eql(u8, name_slice, "backspace"))
        "\x7f"
    else if (std.mem.eql(u8, name_slice, "escape"))
        "\x1b"
    else if (std.mem.eql(u8, name_slice, "up"))
        "\x1b[A"
    else if (std.mem.eql(u8, name_slice, "down"))
        "\x1b[B"
    else if (std.mem.eql(u8, name_slice, "right"))
        "\x1b[C"
    else if (std.mem.eql(u8, name_slice, "left"))
        "\x1b[D"
    else if (std.mem.eql(u8, name_slice, "home"))
        "\x1b[H"
    else if (std.mem.eql(u8, name_slice, "end"))
        "\x1b[F"
    else if (std.mem.eql(u8, name_slice, "insert"))
        "\x1b[2~"
    else if (std.mem.eql(u8, name_slice, "delete"))
        "\x1b[3~"
    else if (std.mem.eql(u8, name_slice, "pageup"))
        "\x1b[5~"
    else if (std.mem.eql(u8, name_slice, "pagedown"))
        "\x1b[6~"
    else if (std.mem.eql(u8, name_slice, "f1"))
        "\x1bOP"
    else if (std.mem.eql(u8, name_slice, "f2"))
        "\x1bOQ"
    else if (std.mem.eql(u8, name_slice, "f3"))
        "\x1bOR"
    else if (std.mem.eql(u8, name_slice, "f4"))
        "\x1bOS"
    else if (std.mem.eql(u8, name_slice, "f5"))
        "\x1b[15~"
    else if (std.mem.eql(u8, name_slice, "f6"))
        "\x1b[17~"
    else if (std.mem.eql(u8, name_slice, "f7"))
        "\x1b[18~"
    else if (std.mem.eql(u8, name_slice, "f8"))
        "\x1b[19~"
    else if (std.mem.eql(u8, name_slice, "f9"))
        "\x1b[20~"
    else if (std.mem.eql(u8, name_slice, "f10"))
        "\x1b[21~"
    else if (std.mem.eql(u8, name_slice, "f11"))
        "\x1b[23~"
    else if (std.mem.eql(u8, name_slice, "f12"))
        "\x1b[24~"
    else
        "";
    
    _ = modifiers; // TODO: handle modifiers
    
    if (sequence.len == 0) {
        return .{ .ptr = null, .len = 0 };
    }
    
    const out = alloc.alloc(u8, sequence.len) catch return .{ .ptr = null, .len = 0 };
    @memcpy(out, sequence);
    
    return .{ .ptr = out.ptr, .len = out.len };
}

export fn ghostty_vt_terminal_dump_scrollback_row(
    terminal_ptr: ?*anyopaque,
    index: u32,
) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const alloc = std.heap.c_allocator;

    // Get scrollback row by index (0 = oldest in history)
    const scrollback_len = ghostty_vt_terminal_scrollback_len(terminal_ptr);
    if (index >= scrollback_len) return .{ .ptr = null, .len = 0 };

    // Use history point type - index 0 is the oldest row in history
    const pt: terminal.point.Point = .{ .history = .{ .x = 0, .y = index } };
    const tl_pin = handle.terminal.screens.active.pages.pin(pt) orelse return .{ .ptr = null, .len = 0 };

    const cols = handle.terminal.cols;
    const br_pt: terminal.point.Point = .{ .history = .{ .x = if (cols > 0) cols - 1 else 0, .y = index } };
    const br_pin = handle.terminal.screens.active.pages.pin(br_pt) orelse return .{ .ptr = null, .len = 0 };

    var builder: std.Io.Writer.Allocating = .init(alloc);

    handle.terminal.screens.active.dumpString(&builder.writer, .{
        .tl = tl_pin,
        .br = br_pin,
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

    const cols = handle.terminal.cols;
    const alloc = std.heap.c_allocator;

    const scrollback_len = ghostty_vt_terminal_scrollback_len(terminal_ptr);
    if (index >= scrollback_len) return .{ .ptr = null, .len = 0 };

    const out = alloc.alloc(CellStyle, cols) catch return .{ .ptr = null, .len = 0 };
    errdefer alloc.free(out);

    const default_fg = handle.default_fg;
    const default_bg = handle.default_bg;

    // Use history point type
    const row_pt: terminal.point.Point = .{ .history = .{ .x = 0, .y = index } };
    const row_pin = handle.terminal.screens.active.pages.pin(row_pt);

    if (row_pin) |pin| {
        const cells = pin.cells(.all);
        var idx: usize = 0;
        for (cells) |*cell| {
            if (idx >= cols) break;
            const style_rec = resolveStyle(handle, pin, cell);

            out[idx] = .{
                .fg_r = style_rec.fg_r,
                .fg_g = style_rec.fg_g,
                .fg_b = style_rec.fg_b,
                .bg_r = style_rec.bg_r,
                .bg_g = style_rec.bg_g,
                .bg_b = style_rec.bg_b,
                .flags = style_rec.flags,
                .color_flags = style_rec.color_flags,
                .fg_palette_idx = style_rec.fg_palette_idx,
                .bg_palette_idx = style_rec.bg_palette_idx,
            };
            idx += 1;
        }
        while (idx < cols) : (idx += 1) {
            out[idx] = .{
                .fg_r = default_fg.r,
                .fg_g = default_fg.g,
                .fg_b = default_fg.b,
                .bg_r = default_bg.r,
                .bg_g = default_bg.g,
                .bg_b = default_bg.b,
                .flags = 0,
                .color_flags = 0x03,
                .fg_palette_idx = 0,
                .bg_palette_idx = 0,
            };
        }
    } else {
        for (out) |*cell| {
            cell.* = .{
                .fg_r = default_fg.r,
                .fg_g = default_fg.g,
                .fg_b = default_fg.b,
                .bg_r = default_bg.r,
                .bg_g = default_bg.g,
                .bg_b = default_bg.b,
                .flags = 0,
                .color_flags = 0x03,
                .fg_palette_idx = 0,
                .bg_palette_idx = 0,
            };
        }
    }

    return .{
        .ptr = @ptrCast(out.ptr),
        .len = cols * @sizeOf(CellStyle),
    };
}

export fn ghostty_vt_terminal_take_scrollback_delta(terminal_ptr: ?*anyopaque) callconv(.c) i32 {
    if (terminal_ptr == null) return 0;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const delta = handle.scrollback_delta;
    handle.scrollback_delta = 0;
    return delta;
}

export fn ghostty_vt_terminal_dump_viewport_row_combined(
    terminal_ptr: ?*anyopaque,
    row: u16,
) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const alloc = std.heap.c_allocator;
    const cols = handle.terminal.cols;

    // Get text
    const tl_pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = row } };
    const tl_pin = handle.terminal.screens.active.pages.pin(tl_pt) orelse return .{ .ptr = null, .len = 0 };
    const br_pt: terminal.point.Point = .{ .viewport = .{ .x = if (cols > 0) cols - 1 else 0, .y = row } };
    const br_pin = handle.terminal.screens.active.pages.pin(br_pt) orelse return .{ .ptr = null, .len = 0 };

    var text_builder: std.Io.Writer.Allocating = .init(alloc);
    handle.terminal.screens.active.dumpString(&text_builder.writer, .{
        .tl = tl_pin,
        .br = br_pin,
        .unwrap = false,
    }) catch return .{ .ptr = null, .len = 0 };
    const text_slice = text_builder.toOwnedSlice() catch return .{ .ptr = null, .len = 0 };
    defer alloc.free(text_slice);

    const text_len: u32 = @intCast(text_slice.len);
    const text_padded_len = (text_slice.len + 3) & ~@as(usize, 3);
    const styles_len = cols * @sizeOf(CellStyle);
    const total_len = 4 + text_padded_len + styles_len;

    const out = alloc.alloc(u8, total_len) catch return .{ .ptr = null, .len = 0 };
    errdefer alloc.free(out);

    // Write text length
    out[0] = @truncate(text_len);
    out[1] = @truncate(text_len >> 8);
    out[2] = @truncate(text_len >> 16);
    out[3] = @truncate(text_len >> 24);

    // Write text
    @memcpy(out[4 .. 4 + text_slice.len], text_slice);
    // Zero padding
    @memset(out[4 + text_slice.len .. 4 + text_padded_len], 0);

    // Write styles
    const default_fg = handle.default_fg;
    const default_bg = handle.default_bg;

    const styles_ptr: [*]CellStyle = @ptrCast(@alignCast(out.ptr + 4 + text_padded_len));

    const row_pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = row } };
    const row_pin = handle.terminal.screens.active.pages.pin(row_pt);

    if (row_pin) |pin| {
        const cells = pin.cells(.all);
        var idx: usize = 0;
        for (cells) |*cell| {
            if (idx >= cols) break;
            const style_rec = resolveStyle(handle, pin, cell);

            styles_ptr[idx] = .{
                .fg_r = style_rec.fg_r,
                .fg_g = style_rec.fg_g,
                .fg_b = style_rec.fg_b,
                .bg_r = style_rec.bg_r,
                .bg_g = style_rec.bg_g,
                .bg_b = style_rec.bg_b,
                .flags = style_rec.flags,
                .color_flags = style_rec.color_flags,
                .fg_palette_idx = style_rec.fg_palette_idx,
                .bg_palette_idx = style_rec.bg_palette_idx,
            };
            idx += 1;
        }
        while (idx < cols) : (idx += 1) {
            styles_ptr[idx] = .{
                .fg_r = default_fg.r,
                .fg_g = default_fg.g,
                .fg_b = default_fg.b,
                .bg_r = default_bg.r,
                .bg_g = default_bg.g,
                .bg_b = default_bg.b,
                .flags = 0,
                .color_flags = 0x03,
                .fg_palette_idx = 0,
                .bg_palette_idx = 0,
            };
        }
    } else {
        var idx: usize = 0;
        while (idx < cols) : (idx += 1) {
            styles_ptr[idx] = .{
                .fg_r = default_fg.r,
                .fg_g = default_fg.g,
                .fg_b = default_fg.b,
                .bg_r = default_bg.r,
                .bg_g = default_bg.g,
                .bg_b = default_bg.b,
                .flags = 0,
                .color_flags = 0x03,
                .fg_palette_idx = 0,
                .bg_palette_idx = 0,
            };
        }
    }

    return .{ .ptr = out.ptr, .len = total_len };
}

export fn ghostty_vt_terminal_dump_viewport_rows_batch(
    terminal_ptr: ?*anyopaque,
    start_row: u16,
    end_row: u16,
) callconv(.c) ghostty_vt_bytes_t {
    if (terminal_ptr == null or start_row >= end_row) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const alloc = std.heap.c_allocator;
    const cols = handle.terminal.cols;
    const row_count = end_row - start_row;

    // Estimate buffer size: 2 (row_count) + rows * (2 + max_text + 2 + styles)
    const estimated_size = 2 + @as(usize, row_count) * (2 + cols * 4 + 2 + cols * 10);
    var buffer = std.ArrayList(u8).initCapacity(alloc, estimated_size) catch return .{ .ptr = null, .len = 0 };
    defer buffer.deinit(alloc);

    // Write row count
    buffer.appendSlice(alloc, &[_]u8{ @truncate(row_count), @truncate(row_count >> 8) }) catch return .{ .ptr = null, .len = 0 };

    const default_fg = handle.default_fg;
    const default_bg = handle.default_bg;

    var row: u16 = start_row;
    while (row < end_row) : (row += 1) {
        // Get text for this row
        const tl_pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = row } };
        const tl_pin = handle.terminal.screens.active.pages.pin(tl_pt);
        const br_pt: terminal.point.Point = .{ .viewport = .{ .x = if (cols > 0) cols - 1 else 0, .y = row } };
        const br_pin = handle.terminal.screens.active.pages.pin(br_pt);

        var text_slice: []const u8 = &[_]u8{};
        var text_builder: std.Io.Writer.Allocating = .init(alloc);
        defer text_builder.deinit();

        if (tl_pin != null and br_pin != null) {
            handle.terminal.screens.active.dumpString(&text_builder.writer, .{
                .tl = tl_pin.?,
                .br = br_pin.?,
                .unwrap = false,
            }) catch {};
            text_slice = text_builder.toOwnedSlice() catch &[_]u8{};
        }

        // Write text length (u16)
        const text_len: u16 = @intCast(@min(text_slice.len, 65535));
        buffer.appendSlice(alloc, &[_]u8{ @truncate(text_len), @truncate(text_len >> 8) }) catch return .{ .ptr = null, .len = 0 };

        // Write text
        buffer.appendSlice(alloc, text_slice[0..text_len]) catch return .{ .ptr = null, .len = 0 };

        // Write cell count (u16)
        buffer.appendSlice(alloc, &[_]u8{ @truncate(cols), @truncate(cols >> 8) }) catch return .{ .ptr = null, .len = 0 };

        // Write styles
        const row_pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = row } };
        const row_pin = handle.terminal.screens.active.pages.pin(row_pt);

        if (row_pin) |pin| {
            const cells = pin.cells(.all);
            var idx: usize = 0;
            for (cells) |*cell| {
                if (idx >= cols) break;
                const style_rec = resolveStyle(handle, pin, cell);

                buffer.appendSlice(alloc, &[_]u8{ style_rec.fg_r, style_rec.fg_g, style_rec.fg_b, style_rec.bg_r, style_rec.bg_g, style_rec.bg_b, style_rec.flags, style_rec.color_flags, style_rec.fg_palette_idx, style_rec.bg_palette_idx }) catch return .{ .ptr = null, .len = 0 };
                idx += 1;
            }
            // Fill remaining cells
            while (idx < cols) : (idx += 1) {
                buffer.appendSlice(alloc, &[_]u8{ default_fg.r, default_fg.g, default_fg.b, default_bg.r, default_bg.g, default_bg.b, 0, 0x03, 0, 0 }) catch return .{ .ptr = null, .len = 0 };
            }
        } else {
            var idx: usize = 0;
            while (idx < cols) : (idx += 1) {
                buffer.appendSlice(alloc, &[_]u8{ default_fg.r, default_fg.g, default_fg.b, default_bg.r, default_bg.g, default_bg.b, 0, 0x03, 0, 0 }) catch return .{ .ptr = null, .len = 0 };
            }
        }
    }

    const slice = buffer.toOwnedSlice(alloc) catch return .{ .ptr = null, .len = 0 };
    return .{ .ptr = slice.ptr, .len = slice.len };
}

// ============================================================
// Feature A: Underline Color per Cell
// ============================================================

const UnderlineColor = extern struct {
    has_color: u8, // 0 = no color (default), 1 = has color
    r: u8,
    g: u8,
    b: u8,
};

export fn ghostty_vt_terminal_get_cell_underline_color(
    terminal_ptr: ?*anyopaque,
    row: u16,
    col: u16,
) callconv(.c) UnderlineColor {
    const no_color: UnderlineColor = .{ .has_color = 0, .r = 0, .g = 0, .b = 0 };
    if (terminal_ptr == null) return no_color;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const pt: terminal.point.Point = .{ .viewport = .{ .x = col, .y = row } };
    const pin = handle.terminal.screens.active.pages.pin(pt) orelse return no_color;
    const rac = pin.rowAndCell();
    const cell = rac.cell;

    const s = pin.style(cell);
    const palette = &handle.terminal.colors.palette.current;
    const ul_color = s.underlineColor(palette) orelse return no_color;

    return .{ .has_color = 1, .r = ul_color.r, .g = ul_color.g, .b = ul_color.b };
}

// ============================================================
// Feature B: Combining Characters (Grapheme Clusters)
// ============================================================

const GraphemeData = extern struct {
    count: u8, // number of extra codepoints (0 = no combining chars)
    codepoints: [8]u32, // extra codepoints beyond the primary one (u21 padded to u32)
};

export fn ghostty_vt_terminal_get_cell_grapheme(
    terminal_ptr: ?*anyopaque,
    row: u16,
    col: u16,
) callconv(.c) GraphemeData {
    const empty: GraphemeData = .{ .count = 0, .codepoints = [_]u32{0} ** 8 };
    if (terminal_ptr == null) return empty;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));

    const pt: terminal.point.Point = .{ .viewport = .{ .x = col, .y = row } };
    const pin = handle.terminal.screens.active.pages.pin(pt) orelse return empty;
    const rac = pin.rowAndCell();
    const cell = rac.cell;

    const extra_cps = pin.grapheme(cell) orelse return empty;
    if (extra_cps.len == 0) return empty;

    var result: GraphemeData = .{ .count = 0, .codepoints = [_]u32{0} ** 8 };
    const limit = @min(extra_cps.len, 8);
    for (extra_cps[0..limit], 0..) |cp, i| {
        result.codepoints[i] = @as(u32, cp);
    }
    result.count = @intCast(limit);
    return result;
}

// ============================================================
// Feature C: DECCKM (Application Cursor Keys) State
// ============================================================

export fn ghostty_vt_terminal_is_app_cursor_keys(terminal_ptr: ?*anyopaque) callconv(.c) bool {
    if (terminal_ptr == null) return false;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    return handle.terminal.modes.get(.cursor_keys);
}

// ============================================================
// Feature D: Scrollback Line Wrapped Flag
// ============================================================

export fn ghostty_vt_terminal_row_is_wrapped(terminal_ptr: ?*anyopaque, row: u16) callconv(.c) bool {
    if (terminal_ptr == null) return false;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    const pt: terminal.point.Point = .{ .viewport = .{ .x = 0, .y = row } };
    const pin = handle.terminal.screens.active.pages.pin(pt) orelse return false;
    const rac = pin.rowAndCell();
    return rac.row.wrap;
}

// ============================================================
// Feature E: Cursor Visibility (DECTCEM, mode 25)
// ============================================================

export fn ghostty_vt_terminal_is_cursor_visible(terminal_ptr: ?*anyopaque) callconv(.c) bool {
    if (terminal_ptr == null) return true;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    return handle.terminal.modes.get(.cursor_visible);
}

// ============================================================
// Feature F: Cursor Style (DECSCUSR)
// Returns: 0=default, 1=block, 2=underline, 3=bar
// ============================================================

export fn ghostty_vt_terminal_cursor_style(terminal_ptr: ?*anyopaque) callconv(.c) u8 {
    if (terminal_ptr == null) return 0;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    return switch (handle.terminal.screens.active.cursor.cursor_style) {
        .block => 1,
        .underline => 2,
        .bar => 3,
        else => 0,
    };
}

// ============================================================
// Feature G: Reverse Video (DECSCNM, mode 5)
// ============================================================

export fn ghostty_vt_terminal_is_reverse_video(terminal_ptr: ?*anyopaque) callconv(.c) bool {
    if (terminal_ptr == null) return false;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    return handle.terminal.modes.get(.reverse_colors);
}

// ============================================================
// Feature H: Generic Mode Query
// ============================================================

export fn ghostty_vt_terminal_is_mode_enabled(terminal_ptr: ?*anyopaque, mode_num: u16, is_ansi: bool) callconv(.c) bool {
    if (terminal_ptr == null) return false;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    const mode = terminal.modes.modeFromInt(mode_num, is_ansi) orelse return false;
    return handle.terminal.modes.get(mode);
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
    const storage = &handle.terminal.screens.active.kitty_images;
    return @intCast(storage.placements.count());
}

export fn ghostty_vt_terminal_get_kitty_placements(
    terminal_ptr: ?*anyopaque,
) callconv(.c) ghostty_vt_bytes_t {
    if (comptime !build_options.kitty_graphics) return .{ .ptr = null, .len = 0 };
    if (terminal_ptr == null) return .{ .ptr = null, .len = 0 };
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    const storage = &handle.terminal.screens.active.kitty_images;

    const count = storage.placements.count();
    if (count == 0) return .{ .ptr = null, .len = 0 };

    const alloc = std.heap.c_allocator;
    const buf = alloc.alloc(KittyPlacementInfo, count) catch return .{ .ptr = null, .len = 0 };

    var i: usize = 0;
    var it = storage.placements.iterator();
    while (it.next()) |entry| {
        const key = entry.key_ptr.*;
        const placement = entry.value_ptr.*;

        var row: u16 = 0;
        var col: u16 = 0;
        var is_virtual = false;

        switch (placement.location) {
            .pin => |pin| {
                if (handle.terminal.screens.active.pages.pointFromPin(.viewport, pin.*)) |pt| {
                    row = @intCast(pt.viewport.y);
                    col = @intCast(pt.viewport.x);
                } else {
                    continue;
                }
            },
            .virtual => {
                is_virtual = true;
            },
        }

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
    const storage = &handle.terminal.screens.active.kitty_images;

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
    return handle.terminal.screens.active.kitty_images.dirty;
}

export fn ghostty_vt_terminal_kitty_graphics_clear_dirty(
    terminal_ptr: ?*anyopaque,
) callconv(.c) void {
    if (comptime !build_options.kitty_graphics) return;
    if (terminal_ptr == null) return;
    const handle: *TerminalHandle = @ptrCast(@alignCast(terminal_ptr.?));
    handle.terminal.screens.active.kitty_images.dirty = false;
}
