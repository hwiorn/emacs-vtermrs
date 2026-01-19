const std = @import("std");

pub fn build(b: *std.Build) void {
    const optimize = b.standardOptimizeOption(.{});
    const target = b.standardTargetOptions(.{});

    const lib = b.addLibrary(.{
        .name = "ghostty_vt",
        .root_module = b.createModule(.{
            .root_source_file = b.path("lib_wrapper.zig"),
            .target = target,
            .optimize = optimize,
        }),
        .linkage = .static,
    });
    lib.linkLibC();

    lib.root_module.addAnonymousImport("unicode_tables", .{
        .root_source_file = b.path("generated/unicode_tables.zig"),
    });
    lib.root_module.addAnonymousImport("symbols_tables", .{
        .root_source_file = b.path("generated/symbols_tables.zig"),
    });

    const terminal_build_options = @import("ghostty_src/terminal/build_options.zig");
    const terminal_opts: terminal_build_options.Options = .{
        .artifact = .lib,
        .oniguruma = false,
        .simd = false,
        .slow_runtime_safety = false,
        .c_abi = true,
    };
    terminal_opts.add(b, lib.root_module);

    const include_step = b.addInstallHeaderFile(
        b.path("../include/ghostty_vt.h"),
        "ghostty_vt.h",
    );

    const lib_install = b.addInstallLibFile(lib.getEmittedBin(), "libghostty_vt.a");
    b.getInstallStep().dependOn(&include_step.step);
    b.getInstallStep().dependOn(&lib_install.step);
}
