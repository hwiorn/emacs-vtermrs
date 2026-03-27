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

    // Manually construct terminal build options so we can enable
    // kitty_graphics independently from oniguruma (which requires the
    // oniguruma regex library we don't link).
    const terminal_build_options = @import("ghostty_src/terminal/build_options.zig");
    const opts = b.addOptions();
    opts.addOption(terminal_build_options.Artifact, "artifact", .lib);
    opts.addOption(bool, "c_abi", true);
    opts.addOption(bool, "oniguruma", false);
    opts.addOption(bool, "simd", false);
    opts.addOption(bool, "slow_runtime_safety", false);
    opts.addOption(bool, "kitty_graphics", true);
    opts.addOption(bool, "tmux_control_mode", false);
    lib.root_module.addOptions("terminal_options", opts);

    const include_step = b.addInstallHeaderFile(
        b.path("../include/ghostty_vt.h"),
        "ghostty_vt.h",
    );

    const lib_install = b.addInstallLibFile(lib.getEmittedBin(), "libghostty_vt.a");
    b.getInstallStep().dependOn(&include_step.step);
    b.getInstallStep().dependOn(&lib_install.step);
}
