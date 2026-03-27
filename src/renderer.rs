#![allow(dead_code)]

use crate::backend::{Cell, CellAttrs, Color, CursorPos, DamageRegion, UnderlineStyle, VtBackend};
use crate::scrollback::RingScrollback;
use anyhow::Result;
use emacs::{Env, IntoLisp, Value};
use rayon::prelude::*;
use similar::{ChangeTag, TextDiff};

use unicode_normalization::UnicodeNormalization;

/// Convert a byte offset in a string to its character offset.
/// For ASCII strings, byte == char so this is identity.
fn byte_to_char_pos(text: &str, byte_pos: usize) -> usize {
    if byte_pos == 0 {
        return 0;
    }
    text.get(..byte_pos)
        .map(|s| s.chars().count())
        .unwrap_or_else(|| text.chars().count())
}

/// Pre-rendered frame data for efficient Elisp application
#[derive(Debug, Clone)]
pub struct PrerenderedFrame {
    /// Full text content of the frame
    pub text: String,
    /// Face spans: (start_byte, end_byte, face_spec)
    /// face_spec is a string like ":foreground \"#FF0000\" :weight bold"
    pub spans: Vec<(usize, usize, String)>,
    /// Cursor position (row, col)
    pub cursor: (u16, u16),
    /// Number of rows
    pub rows: u16,
    /// Number of columns
    pub cols: u16,
}

/// Row hash for diff-based rendering
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RowHash {
    pub hash: u64,
    pub content: String,
    pub spans: Vec<(usize, usize, String)>,
    /// Whether the last non-default background span originally reached the
    /// full terminal row width (before trailing-space trimming).  Only rows
    /// where this is true should have their bg overlay extended to cover `\n`
    /// for `:extend t`.
    pub bg_fills_to_end: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RowDiff {
    /// Row content changed - need full row replacement
    ContentChanged(RowHash),
    /// Only spans changed - can update overlays only
    SpansChanged {
        removed: Vec<(usize, usize)>,
        added: Vec<(usize, usize, String)>,
    },
    /// No change
    Unchanged,
}

/// Text operation for character-level diff
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextOp {
    /// Delete text at [start, end) byte positions
    Delete { start: usize, end: usize },
    /// Insert text at byte offset
    Insert { offset: usize, text: String },
}

/// Overlay operation for character-level diff
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayOp {
    /// Remove overlay at [start, end) byte positions
    Remove { start: usize, end: usize },
    /// Add overlay at [start, end) with face spec
    Add {
        start: usize,
        end: usize,
        face: String,
    },
}

/// Character-level diff result for a single row
#[derive(Debug, Clone)]
pub struct CharDiff {
    /// Text operations to apply (delete first, then insert)
    pub text_ops: Vec<TextOp>,
    /// Overlay operations to apply (remove first, then add)
    pub overlay_ops: Vec<OverlayOp>,
}

/// Protocol variant for an image placement.
#[derive(Debug, Clone)]
pub enum ImagePlacementProtocol {
    /// Kitty Graphics Protocol image, with optional image/placement IDs.
    Kitty {
        image_id: Option<u32>,
        placement_id: Option<u32>,
    },
    /// Sixel image.
    Sixel,
    /// iTerm2 inline image.
    Iterm2,
    /// From the OscInterceptor path; protocol not further distinguished.
    Interceptor,
}

/// Image placement for any protocol (Kitty, Sixel, iTerm2), tracked by screen row.
/// Using screen_row instead of absolute buffer line means placement survives
/// erase-buffer / full_resync_with_scrollback without needing adjustment.
#[derive(Debug, Clone)]
pub struct ImagePlacement {
    /// Path to the image file (temp file or local file).
    pub file_path: String,
    /// 0-based row in the terminal screen where the image starts.
    pub screen_row: i32,
    /// Height of the image in terminal rows.
    pub height: i32,
    /// Unique placement ID for overlay matching.
    pub uid: i64,
    /// Which image protocol produced this placement.
    pub protocol: ImagePlacementProtocol,
}

/// Legacy alias kept for source compatibility.
pub type KittyPlacement = ImagePlacement;

pub struct BatchRenderer {
    last_cursor: CursorPos,
    linenum: i64,
    sb_current: i64,
    sb_pending: i64,
    initialized: bool,
    alt_screen: bool,
    saved_sb_current: i64,
    prev_rows: Vec<Option<RowHash>>,
    sb_window_start: usize,
    sb_window_limit: usize,
    needs_full_rebuild: bool,
    /// Set during resize to trigger screen-only refresh (no scrollback rebuild).
    /// Cleared after cooldown renders post-resize.
    resize_pending: bool,
    /// Counts renders since last handle_resize call. Reset to 0 on each resize.
    /// First render does screen-only refresh; subsequent renders suppress sb_pending.
    resize_render_count: u32,
    /// Image placements (any protocol) tracked as screen rows (stable across scrollback changes).
    image_placements: Vec<ImagePlacement>,
    /// Counter for generating unique placement IDs.
    image_uid_counter: i64,
    /// Active OSC 8 hyperlink URI, if any. Set by HyperlinkStart event, cleared by HyperlinkEnd.
    active_hyperlink_uri: Option<String>,
    /// Last resize dimensions to detect no-op resizes.
    last_resize_height: i64,
    last_resize_cols: u16,
}

/// Build byte position mappings for NFC normalization.
/// Returns (original char-to-byte map, normalized char-to-byte map, original byte-to-char map).
fn build_nfc_position_maps(
    text: &str,
    normalized: &str,
) -> (
    Vec<usize>,
    Vec<usize>,
    std::collections::HashMap<usize, usize>,
) {
    let mut char_to_byte_orig: Vec<usize> = Vec::with_capacity(text.chars().count() + 1);
    let mut byte_pos = 0;
    for ch in text.chars() {
        char_to_byte_orig.push(byte_pos);
        byte_pos += ch.len_utf8();
    }
    char_to_byte_orig.push(byte_pos);

    let mut char_to_byte_norm: Vec<usize> = Vec::with_capacity(normalized.chars().count() + 1);
    let mut byte_pos = 0;
    for ch in normalized.chars() {
        char_to_byte_norm.push(byte_pos);
        byte_pos += ch.len_utf8();
    }
    char_to_byte_norm.push(byte_pos);

    let orig_byte_to_char: std::collections::HashMap<usize, usize> = char_to_byte_orig
        .iter()
        .enumerate()
        .map(|(i, &b)| (b, i))
        .collect();

    (char_to_byte_orig, char_to_byte_norm, orig_byte_to_char)
}

/// Normalize text to NFC form and adjust span byte positions accordingly.
/// This is needed for macOS which uses NFD for Korean filenames.
fn normalize_text_with_spans(
    text: &str,
    spans: Vec<(usize, usize, Color, Color, CellAttrs)>,
) -> (String, Vec<(usize, usize, Color, Color, CellAttrs)>) {
    let normalized: String = text.nfc().collect();

    if text == normalized {
        return (normalized, spans);
    }

    let (_, char_to_byte_norm, orig_byte_to_char) = build_nfc_position_maps(text, &normalized);
    let norm_char_count = char_to_byte_norm.len().saturating_sub(1);

    let adjusted_spans: Vec<(usize, usize, Color, Color, CellAttrs)> = spans
        .into_iter()
        .filter_map(|(start, end, fg, bg, attrs)| {
            let start_char = orig_byte_to_char.get(&start).copied()?;
            let end_char = orig_byte_to_char.get(&end).copied()?;

            if start_char >= norm_char_count || end_char > norm_char_count {
                return None;
            }

            let new_start = char_to_byte_norm
                .get(start_char.min(norm_char_count))
                .copied()?;
            let new_end = char_to_byte_norm
                .get(end_char.min(norm_char_count))
                .copied()?;

            if new_start < new_end {
                Some((new_start, new_end, fg, bg, attrs))
            } else {
                None
            }
        })
        .collect();

    (normalized, adjusted_spans)
}

/// Normalize text to NFC form and adjust string-based span positions.
fn normalize_text_with_string_spans(
    text: &str,
    spans: Vec<(usize, usize, String)>,
) -> (String, Vec<(usize, usize, String)>) {
    let normalized: String = text.nfc().collect();

    if text == normalized {
        return (normalized, spans);
    }

    let (_, char_to_byte_norm, orig_byte_to_char) = build_nfc_position_maps(text, &normalized);
    let norm_char_count = char_to_byte_norm.len().saturating_sub(1);

    let adjusted_spans: Vec<(usize, usize, String)> = spans
        .into_iter()
        .filter_map(|(start, end, face)| {
            let start_char = orig_byte_to_char.get(&start).copied()?;
            let end_char = orig_byte_to_char.get(&end).copied()?;

            if start_char >= norm_char_count || end_char > norm_char_count {
                return None;
            }

            let new_start = char_to_byte_norm
                .get(start_char.min(norm_char_count))
                .copied()?;
            let new_end = char_to_byte_norm
                .get(end_char.min(norm_char_count))
                .copied()?;

            if new_start < new_end {
                Some((new_start, new_end, face))
            } else {
                None
            }
        })
        .collect();

    (normalized, adjusted_spans)
}

fn is_hangul_jamo(c: char) -> bool {
    // Hangul Jamo: U+1100 - U+11FF
    // Hangul Compatibility Jamo: U+3130 - U+318F
    // Hangul Jamo Extended-A: U+A960 - U+A97F
    // Hangul Jamo Extended-B: U+D7B0 - U+D7FF
    matches!(c, '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{A960}'..='\u{A97F}' | '\u{D7B0}'..='\u{D7FF}')
}

/// Unified cell span data for all rendering paths.
#[derive(Debug, Clone)]
struct CellSpan {
    start: usize,
    end: usize,
    fg: Color,
    bg: Color,
    attrs: CellAttrs,
    underline_style: UnderlineStyle,
    underline_color: Option<Color>,
}

/// Unified cell-to-text conversion result.
struct CellRenderResult {
    /// NFC-normalized text
    text: String,
    /// Spans with adjusted byte positions (post-NFC)
    spans: Vec<CellSpan>,
}

/// Convert cells to text and spans using unified logic.
/// Handles Hangul jamo, wide characters, NFC normalization, and span position adjustment.
fn cells_to_text_and_spans(cells: &[Cell], col_limit: Option<u16>) -> CellRenderResult {
    let limit = col_limit.map(|c| c as usize).unwrap_or(cells.len());
    let mut text = String::with_capacity(limit * 4);
    let mut spans: Vec<CellSpan> = Vec::new();

    let mut col = 0usize;
    let mut span_start = 0usize;
    let mut last_fg = Color::Default;
    let mut last_bg = Color::Default;
    let mut last_attrs = CellAttrs::empty();
    let mut last_underline_style = UnderlineStyle::None;
    let mut last_underline_color: Option<Color> = None;
    let mut first_cell = true;

    while col < cells.len() && col < limit {
        let cell = &cells[col];
        let is_jamo = cell.char_count > 0 && is_hangul_jamo(cell.chars[0]);

        // Skip continuation cells (width=0), but keep jamo
        if !is_jamo && cell.width == 0 {
            col += 1;
            continue;
        }

        // Check for span boundary (attribute change)
        if !first_cell
            && (cell.fg != last_fg
                || cell.bg != last_bg
                || cell.attrs != last_attrs
                || cell.underline_style != last_underline_style
                || cell.underline_color != last_underline_color)
        {
            if text.len() > span_start {
                spans.push(CellSpan {
                    start: span_start,
                    end: text.len(),
                    fg: last_fg.clone(),
                    bg: last_bg.clone(),
                    attrs: last_attrs,
                    underline_style: last_underline_style,
                    underline_color: last_underline_color.clone(),
                });
            }
            span_start = text.len();
        }

        last_fg = cell.fg.clone();
        last_bg = cell.bg.clone();
        last_attrs = cell.attrs;
        last_underline_style = cell.underline_style;
        last_underline_color = cell.underline_color.clone();
        first_cell = false;

        // Push character(s)
        if cell.char_count == 0 {
            text.push(' ');
        } else {
            for i in 0..cell.char_count as usize {
                if cell.chars[i] != '\0' {
                    text.push(cell.chars[i]);
                }
            }
        }

        // Step by width (or 1 for jamo)
        let step = if is_jamo {
            1
        } else {
            cell.width.max(1) as usize
        };
        col += step;
    }

    // Final span
    if text.len() > span_start && !first_cell {
        spans.push(CellSpan {
            start: span_start,
            end: text.len(),
            fg: last_fg,
            bg: last_bg,
            attrs: last_attrs,
            underline_style: last_underline_style,
            underline_color: last_underline_color,
        });
    }

    // NFC normalization with span position adjustment
    let normalized: String = text.nfc().collect();
    if text == normalized {
        return CellRenderResult {
            text: normalized,
            spans,
        };
    }

    let (_, char_to_byte_norm, orig_byte_to_char) = build_nfc_position_maps(&text, &normalized);
    let norm_char_count = char_to_byte_norm.len().saturating_sub(1);

    let adjusted_spans = spans
        .into_iter()
        .filter_map(|span| {
            let start_char = orig_byte_to_char.get(&span.start).copied()?;
            let end_char = orig_byte_to_char.get(&span.end).copied()?;

            if start_char >= norm_char_count || end_char > norm_char_count {
                return None;
            }

            let new_start = char_to_byte_norm
                .get(start_char.min(norm_char_count))
                .copied()?;
            let new_end = char_to_byte_norm
                .get(end_char.min(norm_char_count))
                .copied()?;

            if new_start < new_end {
                Some(CellSpan {
                    start: new_start,
                    end: new_end,
                    ..span
                })
            } else {
                None
            }
        })
        .collect();

    CellRenderResult {
        text: normalized,
        spans: adjusted_spans,
    }
}

impl BatchRenderer {
    fn full_resync_with_scrollback(
        &mut self,
        env: &Env,
        backend: &dyn VtBackend,
        scrollback: &RingScrollback,
        height: i64,
        cols: u16,
        cursor: CursorPos,
    ) -> Result<()> {
        let full_damage = DamageRegion {
            start_row: 0,
            end_row: height as u16,
            is_full_redraw: true,
        };

        self.refresh_screen_with_scrollback(env, backend, scrollback, &full_damage, height, cols)?;

        let rows = backend.get_rows();
        self.prev_rows.resize(rows as usize, None);
        let all_rows = backend.get_screen_rows_batch(0, rows);
        for (row_idx, row_cells) in all_rows.iter().enumerate() {
            self.prev_rows[row_idx] = Some(Self::render_cells_to_hash_static(row_cells));
        }

        // NOTE: adjust_cursor is NOT called here. Callers must call it AFTER
        // place_image_overlays to ensure point is set after all buffer/overlay
        // modifications are complete. Image display overlays can confuse Emacs
        // window scrolling if point is set before overlays are created.
        self.last_cursor = cursor;
        Ok(())
    }

    pub fn new() -> Self {
        Self {
            last_cursor: CursorPos { row: 0, col: 0 },
            linenum: 0,
            sb_current: 0,
            sb_pending: 0,
            initialized: false,
            alt_screen: false,
            saved_sb_current: 0,
            prev_rows: Vec::new(),
            sb_window_start: 0,
            sb_window_limit: 0,
            needs_full_rebuild: false,
            resize_pending: false,
            resize_render_count: 0,
            image_placements: Vec::new(),
            image_uid_counter: 0,
            active_hyperlink_uri: None,
            last_resize_height: 0,
            last_resize_cols: 0,
        }
    }

    /// Set the active hyperlink URI (called on HyperlinkStart event).
    /// Pass `None` to clear (called on HyperlinkEnd event).
    pub fn set_hyperlink(&mut self, uri: Option<String>) {
        self.active_hyperlink_uri = uri;
    }

    /// Get the active hyperlink URI, if any.
    pub fn get_hyperlink_uri(&self) -> Option<&str> {
        self.active_hyperlink_uri.as_deref()
    }

    /// Register an image placement for Rust-side tracking (any protocol).
    /// Initially screen_row = -1 (pending). Actual row is determined during
    /// render by scanning the backend screen for blank blocks.
    pub fn register_image(&mut self, file_path: String, height: i32, protocol: ImagePlacementProtocol) -> i64 {
        self.image_uid_counter += 1;
        let uid = self.image_uid_counter;
        self.image_placements.push(ImagePlacement {
            file_path,
            screen_row: -1,
            height,
            uid,
            protocol,
        });
        uid
    }

    /// Register a kitty image placement (backward-compat wrapper for `register_image`).
    #[inline]
    pub fn register_kitty_image(&mut self, file_path: String, height: i32) -> i64 {
        self.register_image(file_path, height, ImagePlacementProtocol::Interceptor)
    }

    /// Clear all tracked image placements (e.g., on alt-screen entry or buffer clear).
    pub fn clear_image_placements(&mut self) {
        self.image_placements.clear();
    }

    /// Backward-compat wrapper for `clear_image_placements`.
    #[inline]
    pub fn clear_kitty_placements(&mut self) {
        self.clear_image_placements();
    }

    /// Place image overlays at correct buffer positions (any protocol).
    /// Scans the BUFFER (scrollback + screen) for blank blocks via Elisp,
    /// then matches placements to blocks. This sees both scrollback and screen.
    fn place_image_overlays(&mut self, env: &Env, _backend: &dyn VtBackend) -> Result<()> {
        if self.image_placements.is_empty() {
            return Ok(());
        }

        // Scan entire buffer for blank blocks via Elisp (sees scrollback + screen)
        let blocks_val = env.call("vtermrs--scan-blank-blocks", [])?;
        let mut blocks: Vec<(i64, i64)> = Vec::new(); // (start_line, height) — 1-indexed
        {
            let mut cur = blocks_val;
            while cur.is_not_nil() {
                let block = env.call("car", [cur])?;
                if let (Ok(start), Ok(height)) = (
                    env.call("car", [block])?.into_rust::<i64>(),
                    env.call("cadr", [block])?.into_rust::<i64>(),
                ) {
                    blocks.push((start, height));
                }
                cur = env.call("cdr", [cur])?;
            }
        }

        // Match placed images to nearest blank block (using buffer line, 1-indexed)
        let mut used = vec![false; blocks.len()];
        for placement in &mut self.image_placements {
            if placement.screen_row >= 0 {
                // screen_row is now used as last-known buffer line (1-indexed)
                let last_line = placement.screen_row as i64;
                let mut best_idx = None;
                let mut best_dist = i64::MAX;
                for (idx, (bstart, _)) in blocks.iter().enumerate() {
                    if !used[idx] {
                        let dist = (last_line - bstart).abs();
                        if dist < best_dist {
                            best_dist = dist;
                            best_idx = Some(idx);
                        }
                    }
                }
                if let Some(idx) = best_idx {
                    placement.screen_row = blocks[idx].0 as i32;
                    used[idx] = true;
                } else {
                    // No matching blank block found — mark as unplaced so it
                    // doesn't protect wrong rows in char-diff.
                    placement.screen_row = -1;
                }
            }
        }

        // Assign pending images (screen_row == -1) to remaining blocks.
        // Newest image → last (bottom) available block.
        let remaining: Vec<usize> = (0..blocks.len()).filter(|i| !used[*i]).collect();
        let mut pending: Vec<usize> = self
            .image_placements
            .iter()
            .enumerate()
            .filter(|(_, p)| p.screen_row < 0)
            .map(|(i, _)| i)
            .collect();
        let mut block_iter = remaining.into_iter().rev();
        pending.reverse();
        for pi in pending {
            if let Some(bi) = block_iter.next() {
                self.image_placements[pi].screen_row = blocks[bi].0 as i32;
            }
        }

        // Remove all existing kitty overlays
        env.call("vtermrs--remove-all-kitty-overlays", [])?;

        // Create overlays at matched buffer lines (1-indexed, used directly)
        for placement in &self.image_placements {
            if placement.screen_row >= 0 {
                let buffer_line = placement.screen_row as i64;
                env.call(
                    "vtermrs--create-kitty-overlay",
                    [
                        placement.file_path.as_str().into_lisp(env)?,
                        buffer_line.into_lisp(env)?,
                        (placement.height as i64).into_lisp(env)?,
                        placement.uid.into_lisp(env)?,
                    ],
                )?;
            }
        }

        // Remove stale placements that couldn't find a blank block.
        // After resize the shell may redraw over the image area, leaving
        // no blank lines.  Stale placements with screen_row = -1 would
        // otherwise protect wrong rows in char-diff, blocking input display.
        self.image_placements.retain(|p| p.screen_row >= 0);

        Ok(())
    }

    /// Backward-compat alias for `place_image_overlays`.
    #[inline]
    fn place_kitty_overlays(&mut self, env: &Env, backend: &dyn VtBackend) -> Result<()> {
        self.place_image_overlays(env, backend)
    }

    /// Rebuild prev_rows cache from current backend state.
    /// Must be called after overlay-path renders in alt-screen mode
    /// so that subsequent char-diff updates have correct baseline.
    pub fn rebuild_prev_rows(&mut self, backend: &dyn VtBackend) {
        let rows = backend.get_rows();
        self.prev_rows.resize(rows as usize, None);
        let all_rows = backend.get_screen_rows_batch(0, rows);
        for (row_idx, row_cells) in all_rows.iter().enumerate() {
            self.prev_rows[row_idx] = Some(Self::render_cells_to_hash_static(row_cells));
        }
    }

    pub fn add_scrollback_pending(&mut self, count: i64) {
        self.sb_pending += count;
    }

    /// Adjust scrollback offset when Elisp performs virtual scroll operations
    /// (trim or load) that change the buffer's scrollback line count.
    pub fn adjust_scrollback_offset(&mut self, delta: i64) {
        self.sb_current += delta;
        self.linenum += delta;
    }

    pub fn handle_resize(&mut self, new_height: i64, new_cols: u16) {
        // Skip no-op resizes to prevent resetting the cooldown counter,
        // which would create an infinite render loop with image overlays.
        if self.initialized
            && new_height == self.last_resize_height
            && new_cols == self.last_resize_cols
        {
            return;
        }
        self.last_resize_height = new_height;
        self.last_resize_cols = new_cols;
        if self.initialized {
            self.linenum = self.sb_current + new_height;
            self.sb_pending = 0;
            self.prev_rows.clear();
            self.resize_pending = true;
            self.resize_render_count = 0;
        }
    }

    pub fn set_alt_screen(&mut self, active: bool, height: i64) -> bool {
        let changed = active != self.alt_screen;
        if active && !self.alt_screen {
            self.saved_sb_current = self.sb_current;
            self.sb_current = 0;
            self.sb_pending = 0;
            self.linenum = height;
        } else if !active && self.alt_screen {
            self.sb_current = self.saved_sb_current;
            self.linenum = self.sb_current + height;
        }
        self.alt_screen = active;
        if changed {
            // Force full rebuild on alt-screen transitions so char-diff
            // prev_rows stay in sync with the actual buffer content.
            self.prev_rows.clear();
            self.needs_full_rebuild = true;
        }
        changed
    }

    pub fn is_alt_screen(&self) -> bool {
        self.alt_screen
    }

    pub fn clear_resize_pending(&mut self) {
        self.resize_pending = false;
    }

    /// Resize refresh: replace screen area only, preserving scrollback in buffer.
    /// Scrollback lines remain untouched; only the screen rows are rebuilt.
    /// Used by char-diff and row-diff modes (hash-based rendering with prev_rows).
    fn resize_screen_diff_mode(
        &mut self,
        env: &Env,
        backend: &dyn VtBackend,
        height: i64,
        cursor: CursorPos,
    ) -> Result<()> {
        // Delete only the screen area (from sb_current+1 to end of buffer)
        let screen_start_line = self.sb_current + 1;
        self.goto_line(env, screen_start_line)?;
        let screen_start_pos: i64 = env.call("point", [])?.into_rust()?;
        let point_max: i64 = env.call("point-max", [])?.into_rust()?;

        if screen_start_pos <= point_max {
            env.call(
                "vtermrs--remove-overlays",
                [
                    screen_start_pos.into_lisp(env)?,
                    point_max.into_lisp(env)?,
                ],
            )?;
            env.call(
                "delete-region",
                [
                    screen_start_pos.into_lisp(env)?,
                    point_max.into_lisp(env)?,
                ],
            )?;
        }

        // Render fresh screen rows
        let rows = backend.get_rows();
        self.prev_rows.resize(rows as usize, None);
        let all_rows = backend.get_screen_rows_batch(0, rows);

        for (row_idx, row_cells) in all_rows.iter().enumerate() {
            let hash = Self::render_cells_to_hash_static(row_cells);

            let start_pos: i64 = env.call("point", [])?.into_rust()?;
            env.call("insert", [hash.content.as_str().into_lisp(env)?])?;

            let has_mb = hash.content.len() != hash.content.chars().count();
            let mut last_bg_overlay: Option<Value> = None;
            for (s, e, face_str) in &hash.spans {
                if !face_str.is_empty() {
                    let (cs, ce) = if has_mb {
                        (
                            byte_to_char_pos(&hash.content, *s),
                            byte_to_char_pos(&hash.content, *e),
                        )
                    } else {
                        (*s, *e)
                    };
                    let span_start = start_pos + cs as i64;
                    let span_end = start_pos + ce as i64;
                    let face_val = self.parse_face_string(env, face_str)?;
                    if face_val.is_not_nil() {
                        let overlay = env.call(
                            "make-overlay",
                            [span_start.into_lisp(env)?, span_end.into_lisp(env)?],
                        )?;
                        env.call("overlay-put", [overlay, env.intern("face")?, face_val])?;
                        if face_str.contains(":background")
                            && hash.bg_fills_to_end
                            && self.alt_screen
                        {
                            last_bg_overlay = Some(overlay);
                        }
                    }
                }
            }

            if (row_idx as i32) < rows as i32 - 1 {
                let line_content_end: i64 = env.call("point", [])?.into_rust()?;
                env.call("insert", ["\n".into_lisp(env)?])?;
                if let Some(ov) = last_bg_overlay {
                    self.extend_overlay_for_newline(env, ov, line_content_end)?;
                }
            }

            self.prev_rows[row_idx] = Some(hash);
        }

        // sb_current unchanged — scrollback in buffer is preserved
        self.linenum = self.sb_current + height;
        self.adjust_cursor(env, cursor)?;
        self.last_cursor = cursor;

        // Set window to show screen area (not scrollback)
        let win = env.call("get-buffer-window", [env.call("current-buffer", [])?])?;
        if win.is_not_nil() {
            self.goto_line(env, screen_start_line)?;
            let pos = env.call("point", [])?;
            env.call("set-window-start", [win, pos])?;
        }

        self.place_kitty_overlays(env, backend)?;
        Ok(())
    }

    pub fn clear_scrollback(&mut self) {
        self.sb_current = 0;
        self.sb_pending = 0;
    }

    fn row_to_linenr(&self, row: i32) -> i64 {
        row as i64 + self.sb_current + 1
    }

    pub fn render_and_flush_with_scrollback(
        &mut self,
        env: &Env,
        backend: &dyn VtBackend,
        scrollback: &RingScrollback,
        damage: &DamageRegion,
    ) -> Result<()> {
        let height = backend.get_rows() as i64;
        let cols = backend.get_cols();
        let cursor = backend.get_cursor();

        // Clear needs_full_rebuild: apply_prerendered_frame does a full rebuild,
        // so the flag is satisfied. Without this, the flag stays stale.
        self.needs_full_rebuild = false;

        let just_initialized = if !self.initialized {
            self.linenum = height;
            self.sb_current = 0;
            env.call("erase-buffer", [])?;
            env.call("vtermrs--remove-overlays", [])?;
            self.refresh_lines(env, backend, 0, height as i32, cols)?;
            self.initialized = true;
            self.sb_window_start = 0;
            self.sb_window_limit = 0;
            true
        } else {
            false
        };

        // Resize: screen-only refresh + cooldown to suppress scrollback full resync
        if self.resize_pending {
            self.resize_render_count += 1;
            self.sb_pending = 0;
            if self.resize_render_count == 1 {
                // First render after resize: replace screen area only, preserve scrollback
                let screen_start_line = self.sb_current + 1;
                self.goto_line(env, screen_start_line)?;
                let screen_start_pos: i64 = env.call("point", [])?.into_rust()?;
                let point_max: i64 = env.call("point-max", [])?.into_rust()?;
                if screen_start_pos <= point_max {
                    env.call("vtermrs--remove-overlays", [screen_start_pos.into_lisp(env)?, point_max.into_lisp(env)?])?;
                    env.call("delete-region", [screen_start_pos.into_lisp(env)?, point_max.into_lisp(env)?])?;
                }
                self.refresh_lines(env, backend, 0, height as i32, cols)?;
                self.linenum = self.sb_current + height;
                self.adjust_cursor(env, cursor)?;
                self.last_cursor = cursor;
                let win = env.call("get-buffer-window", [env.call("current-buffer", [])?])?;
                if win.is_not_nil() {
                    self.goto_line(env, screen_start_line)?;
                    let pos = env.call("point", [])?;
                    env.call("set-window-start", [win, pos])?;
                }
                return Ok(());
            }
            if self.resize_render_count > 20 {
                self.resize_pending = false;
            }
            // Fall through to normal render (with sb_pending suppressed)
        }

        // Skip the second render if we just did the initial render
        if !just_initialized {
            if !self.alt_screen && self.sb_pending > 0 {
                let full_damage = DamageRegion {
                    start_row: 0,
                    end_row: height as u16,
                    is_full_redraw: true,
                };
                self.refresh_screen_with_scrollback(
                    env,
                    backend,
                    scrollback,
                    &full_damage,
                    height,
                    cols,
                )?;
            } else {
                self.refresh_screen_with_scrollback(
                    env, backend, scrollback, damage, height, cols,
                )?;
            }
        }
        self.adjust_cursor(env, cursor)?;
        self.last_cursor = cursor;

        self.place_kitty_overlays(env, backend)?;
        Ok(())
    }

    fn refresh_scrollback_from_ring(
        &mut self,
        env: &Env,
        backend: &dyn VtBackend,
        scrollback: &RingScrollback,
        _damage: &DamageRegion,
        height: i64,
        cols: u16,
    ) -> Result<()> {
        if self.sb_pending <= 0 {
            return Ok(());
        }
        self.sb_pending = 0;

        // Fast path: only update the screen rows in-place (O(height), not O(scrollback)).
        // Scrollback lines in the buffer may become stale, but they're off-screen.
        // A full rebuild (via refresh_screen_with_scrollback) will sync them when
        // the user triggers a force-redraw or the next full-damage event.
        self.refresh_screen_lines(env, backend, height, cols)?;

        // Ensure window shows the screen area
        let win = env.call("get-buffer-window", [env.call("current-buffer", [])?])?;
        if win.is_not_nil() {
            let screen_start = self.sb_current + 1;
            self.goto_line(env, screen_start)?;
            let pos = env.call("point", [])?;
            env.call("set-window-start", [win, pos])?;
        }

        Ok(())
    }

    fn refresh_screen_with_scrollback(
        &mut self,
        env: &Env,
        backend: &dyn VtBackend,
        scrollback: &RingScrollback,
        damage: &DamageRegion,
        height: i64,
        cols: u16,
    ) -> Result<()> {
        let is_full =
            damage.is_full_redraw || (damage.start_row == 0 && damage.end_row >= height as u16);

        if self.alt_screen {
            // Alt-screen always uses apply_prerendered_frame (overlay path).
            // Mixing overlays (from full redraw) with text properties (from partial)
            // causes the partial path to remove overlays without replacing them,
            // leaving the buffer unstyled.
            self.apply_prerendered_frame(env, backend)?;
        } else if is_full {
            // Normal screen full redraw: use overlay (includes scrollback)
            let sb_len = scrollback.len();

            env.call("erase-buffer", [])?;
            env.call("vtermrs--remove-overlays", [])?;

            for i in 0..sb_len {
                let sb_index = sb_len - 1 - i;
                if let Some(line) = scrollback.get(sb_index) {
                    let last_ov = self.render_line_from_cells(env, &line.cells, cols)?;
                    let line_content_end: i64 = env.call("point", [])?.into_rust()?;
                    env.call("insert", ["\n".into_lisp(env)?])?;
                    if let Some(ov) = last_ov {
                        self.extend_overlay_for_newline(env, ov, line_content_end)?;
                    }
                }
            }

            let all_rows = backend.get_screen_rows_batch(0, height as u16);
            for (row_idx, row_cells) in all_rows.iter().enumerate() {
                let last_ov = self.render_line_from_cells(env, row_cells, cols)?;
                if row_idx < all_rows.len() - 1 {
                    let line_content_end: i64 = env.call("point", [])?.into_rust()?;
                    env.call("insert", ["\n".into_lisp(env)?])?;
                    if let Some(ov) = last_ov {
                        self.extend_overlay_for_newline(env, ov, line_content_end)?;
                    }
                }
            }

            self.sb_current = sb_len as i64;
            // image_placements use screen_row (relative to screen start), so
            // they don't need adjustment when sb_current changes.
            self.linenum = self.sb_current + height;
            self.sb_pending = 0;
            self.sb_window_start = 0;
            self.sb_window_limit = sb_len;

            let win = env.call("get-buffer-window", [env.call("current-buffer", [])?])?;
            if win.is_not_nil() {
                let screen_start_line = self.sb_current + 1;
                self.goto_line(env, screen_start_line)?;
                let screen_start_pos = env.call("point", [])?;
                env.call("set-window-start", [win, screen_start_pos])?;
            }
        } else {
            // Normal screen partial update: use overlay-based rendering
            // (must match initial render which uses overlays via render_line_from_cells)
            self.refresh_damaged_screen_rows(env, backend, damage, height, cols)?;
        }

        Ok(())
    }

    fn refresh_damaged_screen_rows(
        &mut self,
        env: &Env,
        backend: &dyn VtBackend,
        damage: &DamageRegion,
        height: i64,
        cols: u16,
    ) -> Result<()> {
        let screen_start_line = self.sb_current + 1;

        let (start_row, end_row) = if damage.is_full_redraw {
            (0u16, height as u16)
        } else {
            (damage.start_row, damage.end_row.min(height as u16))
        };

        let all_rows = backend.get_screen_rows_batch(start_row, end_row);

        for (idx, cells) in all_rows.iter().enumerate() {
            let row = start_row as i64 + idx as i64;
            let linenr = screen_start_line + row;
            self.goto_line(env, linenr)?;

            let line_start = env.call("line-beginning-position", [])?;
            let line_end = env.call("line-end-position", [])?;

            // Remove overlays BEFORE deleting text (positions invalid after delete)
            env.call(
                "vtermrs--remove-overlays",
                [
                    line_start,
                    line_end,
                    env.intern("vtermrs")?,
                    true.into_lisp(env)?,
                ],
            )?;
            env.call("delete-region", [line_start, line_end])?;

            let last_ov = self.render_line_from_cells(env, cells, cols)?;
            // \n already exists in buffer; extend last bg overlay to cover it
            if row < height - 1 {
                if let Some(ov) = last_ov {
                    let line_content_end: i64 = env.call("line-end-position", [])?.into_rust()?;
                    self.extend_overlay_for_newline(env, ov, line_content_end)?;
                }
            }
        }

        let max_linenum = self.sb_current + height;
        if self.linenum > max_linenum {
            let del_cnt = self.linenum - max_linenum;
            let del_linenr = max_linenum + 1;
            self.goto_line(env, del_linenr)?;
            self.delete_lines(env, del_cnt)?;
            self.linenum = max_linenum;
        }

        Ok(())
    }

    fn refresh_screen_lines(
        &mut self,
        env: &Env,
        backend: &dyn VtBackend,
        height: i64,
        cols: u16,
    ) -> Result<()> {
        let screen_start_line = self.sb_current + 1;

        let all_rows = backend.get_screen_rows_batch(0, height as u16);

        for (row, cells) in all_rows.iter().enumerate() {
            let linenr = screen_start_line + row as i64;
            self.goto_line(env, linenr)?;

            let line_start = env.call("line-beginning-position", [])?;
            let line_end = env.call("line-end-position", [])?;

            // Remove overlays BEFORE deleting text (positions invalid after delete)
            env.call(
                "vtermrs--remove-overlays",
                [
                    line_start,
                    line_end,
                    env.intern("vtermrs")?,
                    true.into_lisp(env)?,
                ],
            )?;
            env.call("delete-region", [line_start, line_end])?;

            let last_ov = self.render_line_from_cells(env, cells, cols)?;
            // \n already exists in buffer; extend last bg overlay to cover it
            if (row as i64) < height - 1 {
                if let Some(ov) = last_ov {
                    let line_content_end: i64 = env.call("line-end-position", [])?.into_rust()?;
                    self.extend_overlay_for_newline(env, ov, line_content_end)?;
                }
            }
        }

        let max_linenum = self.sb_current + height;
        if self.linenum > max_linenum {
            let del_cnt = self.linenum - max_linenum;
            let del_linenr = max_linenum + 1;
            self.goto_line(env, del_linenr)?;
            self.delete_lines(env, del_cnt)?;
            self.linenum = max_linenum;
        }

        Ok(())
    }

    fn refresh_damaged_rows(
        &self,
        env: &Env,
        backend: &dyn VtBackend,
        damage: &DamageRegion,
        cols: u16,
    ) -> Result<()> {
        let start_row = damage.start_row;
        let end_row = damage.end_row;

        if end_row <= start_row {
            return Ok(());
        }

        let all_rows = backend.get_screen_rows_batch(start_row, end_row);

        for (idx, row_cells) in all_rows.iter().enumerate() {
            let row = start_row as i32 + idx as i32;
            let linenr = self.row_to_linenr(row);
            self.goto_line(env, linenr)?;

            let line_start: i64 = env.call("point", [])?.into_rust()?;
            let line_end = env.call("line-end-position", [])?;

            env.call("vtermrs--remove-overlays", [line_start.into_lisp(env)?, line_end])?;
            env.call("delete-region", [line_start.into_lisp(env)?, line_end])?;

            let last_ov = self.render_line_from_cells(env, row_cells, cols)?;
            // \n already in buffer; extend last bg overlay to cover it
            if (row as u16) < backend.get_rows() - 1 {
                if let Some(ov) = last_ov {
                    let line_content_end: i64 = env.call("line-end-position", [])?.into_rust()?;
                    self.extend_overlay_for_newline(env, ov, line_content_end)?;
                }
            }
        }

        Ok(())
    }

    fn refresh_screen_overlay(
        &self,
        env: &Env,
        backend: &dyn VtBackend,
        rows: i32,
        cols: u16,
    ) -> Result<()> {
        env.call("erase-buffer", [])?;
        env.call("vtermrs--remove-overlays", [])?;

        let all_rows = backend.get_screen_rows_batch(0, rows as u16);
        for (row_idx, row_cells) in all_rows.iter().enumerate() {
            let last_ov = self.render_line_from_cells(env, row_cells, cols)?;
            if row_idx < rows as usize - 1 {
                let line_content_end: i64 = env.call("point", [])?.into_rust()?;
                env.call("insert", ["\n".into_lisp(env)?])?;
                if let Some(ov) = last_ov {
                    self.extend_overlay_for_newline(env, ov, line_content_end)?;
                }
            }
        }

        Ok(())
    }

    /// Batch pre-rendering for alt screen: 3 + N funcalls (vs ~96 for row-by-row)
    pub fn apply_prerendered_frame(&self, env: &Env, backend: &dyn VtBackend) -> Result<()> {
        let frame = self.prerender_frame(backend);

        env.call("erase-buffer", [])?;
        env.call("vtermrs--remove-overlays", [])?;
        env.call("insert", [frame.text.as_str().into_lisp(env)?])?;

        // Build byte-to-char map for multi-byte text (overlay positions are char-based)
        let has_multibyte = frame.text.len() != frame.text.chars().count();
        let byte_to_char: Option<std::collections::HashMap<usize, usize>> = if has_multibyte {
            let mut map = std::collections::HashMap::new();
            let mut char_idx = 0usize;
            for (byte_idx, _) in frame.text.char_indices() {
                map.insert(byte_idx, char_idx);
                char_idx += 1;
            }
            map.insert(frame.text.len(), char_idx);
            Some(map)
        } else {
            None
        };

        for (start, end, face_str) in &frame.spans {
            if !face_str.is_empty() {
                let face = self.parse_face_string(env, face_str)?;
                if face.is_not_nil() {
                    let (char_start, char_end) = if let Some(ref map) = byte_to_char {
                        (
                            *map.get(start).unwrap_or(start),
                            *map.get(end).unwrap_or(end),
                        )
                    } else {
                        (*start, *end)
                    };
                    let overlay_start = (char_start + 1) as i64;
                    let overlay_end = (char_end + 1) as i64;
                    let overlay = env.call(
                        "make-overlay",
                        [overlay_start.into_lisp(env)?, overlay_end.into_lisp(env)?],
                    )?;
                    env.call("overlay-put", [overlay, env.intern("face")?, face])?;
                }
            }
        }

        let cursor = backend.get_cursor();
        self.adjust_cursor(env, cursor)?;

        Ok(())
    }

    fn refresh_screen_text_property(
        &self,
        env: &Env,
        backend: &dyn VtBackend,
        rows: i32,
        cols: u16,
    ) -> Result<()> {
        let mut text = String::with_capacity((rows as usize) * (cols as usize + 1));
        let mut spans: Vec<(usize, usize, Color, Color, CellAttrs)> = Vec::new();

        let all_rows = backend.get_screen_rows_batch(0, rows as u16);

        let mut pos = 0usize;
        for (row_idx, row_cells) in all_rows.iter().enumerate() {
            let mut col = 0usize;
            let mut span_start = pos;
            let mut last_fg = Color::Default;
            let mut last_bg = Color::Default;
            let mut last_attrs = CellAttrs::empty();
            let mut first_cell = true;

            while col < row_cells.len() && col < cols as usize {
                let cell = &row_cells[col];

                if cell.width == 0 {
                    col += 1;
                    continue;
                }

                if !first_cell
                    && (cell.fg != last_fg || cell.bg != last_bg || cell.attrs != last_attrs)
                {
                    if pos > span_start {
                        spans.push((
                            span_start,
                            pos,
                            last_fg.clone(),
                            last_bg.clone(),
                            last_attrs,
                        ));
                    }
                    span_start = pos;
                }

                last_fg = cell.fg.clone();
                last_bg = cell.bg.clone();
                last_attrs = cell.attrs;
                first_cell = false;

                if cell.char_count == 0 {
                    text.push(' ');
                    pos += 1;
                } else {
                    for i in 0..cell.char_count as usize {
                        let ch = if cell.chars[i] == '\0' {
                            ' '
                        } else {
                            cell.chars[i]
                        };
                        text.push(ch);
                        pos += ch.len_utf8();
                    }
                }

                col += cell.width as usize;
            }

            if pos > span_start {
                spans.push((
                    span_start,
                    pos,
                    last_fg.clone(),
                    last_bg.clone(),
                    last_attrs,
                ));
            }

            if row_idx < rows as usize - 1 {
                text.push('\n');
                pos += 1;
            }
        }

        let (normalized_text, normalized_spans) = normalize_text_with_spans(&text, spans);

        env.call("erase-buffer", [])?;
        env.call("insert", [normalized_text.as_str().into_lisp(env)?])?;

        // Span positions are byte offsets; Emacs positions are character-based
        let has_multibyte = normalized_text.len() != normalized_text.chars().count();

        for (start, end, fg, bg, attrs) in normalized_spans {
            let face = self.build_face(env, &fg, &bg, &attrs)?;
            if face.is_not_nil() {
                let (cs, ce) = if has_multibyte {
                    (
                        byte_to_char_pos(&normalized_text, start),
                        byte_to_char_pos(&normalized_text, end),
                    )
                } else {
                    (start, end)
                };
                let start_pos = (cs + 1) as i64;
                let end_pos = (ce + 1) as i64;
                env.call(
                    "put-text-property",
                    [
                        start_pos.into_lisp(env)?,
                        end_pos.into_lisp(env)?,
                        env.intern("face")?,
                        face,
                    ],
                )?;
            }
        }

        Ok(())
    }

    fn refresh_damaged_rows_text_property(
        &self,
        env: &Env,
        backend: &dyn VtBackend,
        damage: &DamageRegion,
        cols: u16,
    ) -> Result<()> {
        let start_row = damage.start_row as i32;
        let end_row = damage.end_row as i32;

        if end_row <= start_row {
            return Ok(());
        }

        for row in start_row..end_row {
            let linenr = self.row_to_linenr(row);

            // Check if linenr is within buffer bounds
            let max_line: i64 = env
                .call("line-number-at-pos", [env.call("point-max", [])?])?
                .into_rust()?;
            if linenr > max_line {
                continue;
            }

            self.goto_line(env, linenr)?;

            let line_start: i64 = env.call("point", [])?.into_rust()?;
            let line_end: i64 = env.call("line-end-position", [])?.into_rust()?;
            let point_max: i64 = env.call("point-max", [])?.into_rust()?;

            // Clamp to buffer bounds
            let line_end = line_end.min(point_max);

            if line_start >= point_max {
                continue;
            }

            // Remove both overlays and text properties before replacing content.
            // apply_prerendered_frame uses overlays for full redraws; without this,
            // those overlays become zero-width zombies when delete-region shrinks them.
            env.call(
                "vtermrs--remove-overlays",
                [line_start.into_lisp(env)?, line_end.into_lisp(env)?],
            )?;
            env.call(
                "remove-text-properties",
                [
                    line_start.into_lisp(env)?,
                    line_end.into_lisp(env)?,
                    env.call("list", [env.intern("face")?, env.intern("nil")?])?,
                ],
            )?;
            env.call(
                "delete-region",
                [line_start.into_lisp(env)?, line_end.into_lisp(env)?],
            )?;

            let (text, spans) = self.render_row_text_property(backend, row, cols);
            env.call("insert", [text.as_str().into_lisp(env)?])?;

            // Span positions are byte offsets; Emacs positions are character-based
            let has_multibyte = text.len() != text.chars().count();

            let row_start = line_start as usize;
            for (start, end, fg, bg, attrs) in spans {
                let face = self.build_face(env, &fg, &bg, &attrs)?;
                if face.is_not_nil() {
                    let (cs, ce) = if has_multibyte {
                        (byte_to_char_pos(&text, start), byte_to_char_pos(&text, end))
                    } else {
                        (start, end)
                    };
                    let start_pos = (row_start + cs) as i64;
                    let end_pos = (row_start + ce) as i64;

                    // Clamp to buffer bounds
                    let start_pos = start_pos.min(point_max);
                    let end_pos = end_pos.min(point_max);

                    if start_pos >= point_max || start_pos >= end_pos {
                        continue;
                    }

                    env.call(
                        "put-text-property",
                        [
                            start_pos.into_lisp(env)?,
                            end_pos.into_lisp(env)?,
                            env.intern("face")?,
                            face,
                        ],
                    )?;
                }
            }
        }

        Ok(())
    }

    fn render_row_text_property(
        &self,
        backend: &dyn VtBackend,
        row: i32,
        cols: u16,
    ) -> (String, Vec<(usize, usize, Color, Color, CellAttrs)>) {
        let rows = backend.get_rows_batch(row, row + 1);
        if let Some(row_cells) = rows.into_iter().next() {
            self.render_cells_text_property(&row_cells, cols)
        } else {
            (String::new(), Vec::new())
        }
    }

    fn render_cells_text_property(
        &self,
        row_cells: &[Cell],
        cols: u16,
    ) -> (String, Vec<(usize, usize, Color, Color, CellAttrs)>) {
        use unicode_width::UnicodeWidthChar;

        let mut text = String::with_capacity(cols as usize);
        let mut spans: Vec<(usize, usize, Color, Color, CellAttrs)> = Vec::new();

        let mut col = 0usize;
        let mut pos = 0usize;
        let mut span_start = 0usize;
        let mut last_fg = Color::Default;
        let mut last_bg = Color::Default;
        let mut last_attrs = CellAttrs::empty();
        let mut first_cell = true;

        let mut skip_next = false;
        while col < row_cells.len() && col < cols as usize {
            let cell = &row_cells[col];

            // Skip continuation cells: width=0 only
            if cell.width == 0 {
                col += 1;
                continue;
            }

            // If previous was wide char, check if this is a continuation cell
            if skip_next {
                skip_next = false;
                // Only skip if this looks like a true continuation cell (char_count=0 or null char)
                if cell.char_count == 0 || (cell.char_count == 1 && cell.chars[0] == '\0') {
                    col += 1;
                    continue;
                }
                // Otherwise, it's a real character (including space) - don't skip
            }

            if !first_cell && (cell.fg != last_fg || cell.bg != last_bg || cell.attrs != last_attrs)
            {
                if pos > span_start {
                    spans.push((
                        span_start,
                        pos,
                        last_fg.clone(),
                        last_bg.clone(),
                        last_attrs,
                    ));
                }
                span_start = pos;
            }

            last_fg = cell.fg.clone();
            last_bg = cell.bg.clone();
            last_attrs = cell.attrs;
            first_cell = false;

            if cell.char_count == 0 {
                text.push(' ');
                pos += 1;
            } else {
                for i in 0..cell.char_count as usize {
                    let ch = if cell.chars[i] == '\0' {
                        ' '
                    } else {
                        cell.chars[i]
                    };
                    text.push(ch);
                    pos += ch.len_utf8();
                    if i == 0 && ch.width().unwrap_or(1) > 1 {
                        skip_next = true;
                    }
                }
            }

            col += 1;
        }

        if pos > span_start {
            spans.push((span_start, pos, last_fg, last_bg, last_attrs));
        }

        let (normalized_text, normalized_spans) = normalize_text_with_spans(&text, spans);

        (normalized_text, normalized_spans)
    }

    fn delete_overlays_in_region(&self, env: &Env, start_row: i32, end_row: i32) -> Result<()> {
        let start_linenr = self.row_to_linenr(start_row);
        let end_linenr = self.row_to_linenr(end_row);

        self.goto_line(env, start_linenr)?;
        let start_pos = env.call("point", [])?;

        self.goto_line(env, end_linenr)?;
        let end_pos = env.call("line-end-position", [])?;

        env.call("vtermrs--remove-overlays", [start_pos, end_pos])?;
        Ok(())
    }

    fn refresh_lines(
        &self,
        env: &Env,
        backend: &dyn VtBackend,
        start_row: i32,
        end_row: i32,
        cols: u16,
    ) -> Result<()> {
        let height = backend.get_rows() as i32;
        for row in start_row..end_row {
            self.render_line(env, backend, row, cols)?;
            if row < height - 1 {
                env.call("insert", ["\n".into_lisp(env)?])?;
            }
        }
        Ok(())
    }

    fn refresh_lines_with_newlines(
        &self,
        env: &Env,
        backend: &dyn VtBackend,
        start_row: i32,
        end_row: i32,
        cols: u16,
        newline_count: i64,
    ) -> Result<()> {
        let _num_rows = end_row - start_row;
        for (i, row) in (start_row..end_row).enumerate() {
            self.render_line(env, backend, row, cols)?;
            if (i as i64) < newline_count {
                env.call("insert", ["\n".into_lisp(env)?])?;
            }
        }
        Ok(())
    }

    fn goto_line(&self, env: &Env, linenr: i64) -> Result<()> {
        env.call("goto-char", [env.call("point-min", [])?])?;
        if linenr > 1 {
            env.call("forward-line", [(linenr - 1).into_lisp(env)?])?;
        }
        Ok(())
    }

    fn delete_lines(&self, env: &Env, count: i64) -> Result<()> {
        if count <= 0 {
            return Ok(());
        }
        let start: i64 = env.call("point", [])?.into_rust()?;
        env.call("forward-line", [count.into_lisp(env)?])?;
        let end: i64 = env.call("point", [])?.into_rust()?;
        env.call(
            "delete-region",
            [start.into_lisp(env)?, end.into_lisp(env)?],
        )?;
        Ok(())
    }

    fn adjust_cursor(&self, env: &Env, cursor: CursorPos) -> Result<()> {
        let linenr = self.row_to_linenr(cursor.row as i32);
        self.goto_line(env, linenr)?;

        if cursor.col > 0 {
            let line_end: i64 = env.call("line-end-position", [])?.into_rust()?;
            let target_col = cursor.col as i64;
            let mut accumulated: i64 = 0;
            while accumulated < target_col {
                let pos: i64 = env.call("point", [])?.into_rust()?;
                if pos >= line_end {
                    break;
                }
                let ch = env.call("char-after", [])?;
                if !ch.is_not_nil() {
                    break;
                }
                let w: i64 = env.call("char-width", [ch])?.into_rust()?;
                if accumulated + w > target_col {
                    break;
                }
                accumulated += w;
                env.call("forward-char", [1i64.into_lisp(env)?])?;
            }
        }

        // Sync window-point so the window follows cursor even when the render
        // runs from a timer callback (where the vtermrs window may not be
        // the selected window, causing goto-char to update buffer point but
        // not window-point).
        let win = env.call("get-buffer-window", [env.call("current-buffer", [])?])?;
        if win.is_not_nil() {
            let pt = env.call("point", [])?;
            env.call("set-window-point", [win, pt])?;
        }

        Ok(())
    }

    fn render_line(&self, env: &Env, backend: &dyn VtBackend, row: i32, cols: u16) -> Result<()> {
        let rows = backend.get_rows_batch(row, row + 1);
        let row_cells = match rows.into_iter().next() {
            Some(cells) => cells,
            None => return Ok(()),
        };

        self.render_line_from_cells(env, &row_cells, cols)?;
        Ok(())
    }

    /// Extend an overlay by 1 position to cover `\n`, making `:extend t` effective.
    /// Only extends when the overlay reaches the end of the line content
    /// (`line_content_end`).  Partial bg overlays (e.g., colored text in the
    /// middle of a line) should NOT extend to the window edge.
    fn extend_overlay_for_newline(
        &self,
        env: &Env,
        overlay: Value<'_>,
        line_content_end: i64,
    ) -> Result<()> {
        let ov_end: i64 = env.call("overlay-end", [overlay])?.into_rust()?;
        if ov_end >= line_content_end {
            let ov_start = env.call("overlay-start", [overlay])?;
            env.call("move-overlay", [overlay, ov_start, (ov_end + 1).into_lisp(env)?])?;
        }
        Ok(())
    }

    /// Render a row's cells into the buffer with overlays.
    /// Returns the last overlay that has a background color, so callers
    /// can extend it to cover `\n` for `:extend t` to work at EOL.
    fn render_line_from_cells<'a>(&self, env: &'a Env, row_cells: &[Cell], cols: u16) -> Result<Option<Value<'a>>> {
        if row_cells.is_empty() {
            return Ok(None);
        }

        let result = cells_to_text_and_spans(row_cells, Some(cols));
        let full_row_len = result.text.len();

        // Trim trailing whitespace but preserve trailing spaces with non-default
        // background color (used by alt-screen apps for row background fill).
        let text_end = result.text.trim_end().len();
        let non_default_bg_spans = result
            .spans
            .iter()
            .filter(|span| !matches!(span.bg, Color::Default));
        let bg_start = non_default_bg_spans.clone().map(|s| s.start).min().unwrap_or(full_row_len);
        let bg_end = non_default_bg_spans.map(|s| s.end).max().unwrap_or(0);
        let trimmed_len = text_end.max(bg_end).min(full_row_len);

        // Check if non-default bg fills the ENTIRE row (from column 0 to end).
        // Partial bg that only reaches the end (e.g., autocomplete BCE from mid-row)
        // must NOT extend — only full-row bg fills (vim/htop status bars) should.
        let bg_fills_to_end = bg_start == 0 && bg_end >= full_row_len && full_row_len > 0;
        let content = &result.text[..trimmed_len];

        let start_pos: i64 = env.call("point", [])?.into_rust()?;
        env.call("insert", [content.into_lisp(env)?])?;

        // Span positions are byte offsets but Emacs overlay positions are character-based.
        // For ASCII text these are identical; for multi-byte text we need conversion.
        let has_multibyte = content.len() != content.chars().count();

        // Build byte-to-char map only when needed (multi-byte text present)
        let byte_to_char: Option<std::collections::HashMap<usize, usize>> = if has_multibyte {
            let mut map = std::collections::HashMap::new();
            let mut char_idx = 0usize;
            for (byte_idx, _) in content.char_indices() {
                map.insert(byte_idx, char_idx);
                char_idx += 1;
            }
            map.insert(content.len(), char_idx);
            Some(map)
        } else {
            None
        };

        let mut last_bg_overlay: Option<Value> = None;

        for span in &result.spans {
            if span.start >= trimmed_len {
                continue;
            }
            let span_end = span.end.min(trimmed_len);
            if span.start >= span_end {
                continue;
            }
            let face = self.build_face(env, &span.fg, &span.bg, &span.attrs)?;
            if face.is_not_nil() {
                let (char_start, char_end) = if let Some(ref map) = byte_to_char {
                    (
                        *map.get(&span.start).unwrap_or(&span.start),
                        *map.get(&span_end).unwrap_or(&span_end),
                    )
                } else {
                    (span.start, span_end)
                };
                let overlay_start = start_pos + char_start as i64;
                let overlay_end = start_pos + char_end as i64;
                let overlay = env.call(
                    "make-overlay",
                    [overlay_start.into_lisp(env)?, overlay_end.into_lisp(env)?],
                )?;
                env.call("overlay-put", [overlay, env.intern("face")?, face])?;
                env.call(
                    "overlay-put",
                    [overlay, env.intern("vtermrs")?, true.into_lisp(env)?],
                )?;
                if !matches!(span.bg, Color::Default) && bg_fills_to_end && self.alt_screen {
                    last_bg_overlay = Some(overlay);
                }
            }
        }

        Ok(last_bg_overlay)
    }

    fn create_overlay(
        &self,
        env: &Env,
        start: i64,
        end: i64,
        cell: &crate::backend::Cell,
    ) -> Result<()> {
        let face = self.build_face(env, &cell.fg, &cell.bg, &cell.attrs)?;
        if face.is_not_nil() {
            let overlay = env.call("make-overlay", [start.into_lisp(env)?, end.into_lisp(env)?])?;
            env.call("overlay-put", [overlay, env.intern("face")?, face])?;
            env.call(
                "overlay-put",
                [overlay, env.intern("vtermrs")?, true.into_lisp(env)?],
            )?;
        }
        Ok(())
    }

    fn is_eol(&self, backend: &dyn VtBackend, row: i32, start_col: u16, cols: u16) -> bool {
        let mut col = start_col;
        while col < cols {
            let cell = backend.get_cell(row, col);
            if cell.char() != '\0' {
                return false;
            }
            col += cell.width.max(1) as u16;
        }
        true
    }

    fn compare_cells(&self, a: &crate::backend::Cell, b: &crate::backend::Cell) -> bool {
        a.fg == b.fg && a.bg == b.bg && a.attrs == b.attrs
    }

    fn build_face<'a>(
        &self,
        env: &'a Env,
        fg: &Color,
        bg: &Color,
        attrs: &CellAttrs,
    ) -> Result<Value<'a>> {
        let mut props: Vec<Value> = Vec::with_capacity(16);

        if let Some(fg_val) = self.color_to_value(env, fg)? {
            props.push(env.intern(":foreground")?);
            props.push(fg_val);
        }

        if let Some(bg_val) = self.color_to_value(env, bg)? {
            props.push(env.intern(":background")?);
            props.push(bg_val);
            // Extend background to window edge at end of line (Emacs 27+)
            props.push(env.intern(":extend")?);
            props.push(env.intern("t")?);
        }

        if attrs.contains(CellAttrs::BOLD) {
            props.push(env.intern(":weight")?);
            props.push(env.intern("bold")?);
        }

        if attrs.contains(CellAttrs::ITALIC) {
            props.push(env.intern(":slant")?);
            props.push(env.intern("italic")?);
        }

        if attrs.contains(CellAttrs::UNDERLINE) || self.active_hyperlink_uri.is_some() {
            props.push(env.intern(":underline")?);
            props.push(env.intern("t")?);
        }

        if attrs.contains(CellAttrs::STRIKE) {
            props.push(env.intern(":strike-through")?);
            props.push(env.intern("t")?);
        }

        if attrs.contains(CellAttrs::REVERSE) {
            props.push(env.intern(":inverse-video")?);
            props.push(env.intern("t")?);
        }

        if attrs.contains(CellAttrs::DIM) && !attrs.contains(CellAttrs::BOLD) {
            props.push(env.intern(":weight")?);
            props.push(env.intern("light")?);
        }

        if attrs.contains(CellAttrs::CONCEAL) {
            props.push(env.intern(":foreground")?);
            if let Some(bg_val) = self.color_to_value(env, bg)? {
                props.push(bg_val);
            } else {
                props.push(env.intern("unspecified")?);
            }
        }

        if props.is_empty() {
            return env.intern("nil");
        }

        env.call("list", &props)
    }

    fn color_to_value<'a>(&self, env: &'a Env, color: &Color) -> Result<Option<Value<'a>>> {
        match color {
            Color::Default => Ok(None),
            Color::Indexed(idx) => {
                let args = env.call("list", &[])?;
                let result =
                    env.call("vtermrs--get-color", [(*idx as i64).into_lisp(env)?, args])?;
                if result.is_not_nil() {
                    Ok(Some(result))
                } else {
                    Ok(None)
                }
            }
            Color::Rgb(r, g, b) => {
                let color_str = format!("#{:02X}{:02X}{:02X}", r, g, b);
                Ok(Some(color_str.into_lisp(env)?))
            }
        }
    }

    fn color_to_string(&self, color: &Color) -> Option<String> {
        Self::color_to_string_static(color)
    }

    pub fn build_face_string_static(fg: &Color, bg: &Color, attrs: &CellAttrs) -> String {
        Self::build_face_string_with_underline(fg, bg, attrs, &UnderlineStyle::None, &None)
    }

    pub fn build_face_string_with_underline(
        fg: &Color,
        bg: &Color,
        attrs: &CellAttrs,
        underline_style: &UnderlineStyle,
        underline_color: &Option<Color>,
    ) -> String {
        let mut parts = Vec::new();

        if let Some(fg_str) = Self::color_to_string_static(fg) {
            parts.push(format!(":foreground \"{}\"", fg_str));
        }
        if let Some(bg_str) = Self::color_to_string_static(bg) {
            parts.push(format!(":background \"{}\"", bg_str));
            parts.push(":extend t".to_string());
        }
        if attrs.contains(CellAttrs::BOLD) {
            parts.push(":weight bold".to_string());
        }
        if attrs.contains(CellAttrs::ITALIC) {
            parts.push(":slant italic".to_string());
        }

        // Underline with style and color support
        if underline_style.is_underlined() || attrs.contains(CellAttrs::UNDERLINE) {
            let style = if underline_style.is_underlined() {
                *underline_style
            } else {
                UnderlineStyle::Single
            };

            let style_str = match style {
                UnderlineStyle::None => "",
                UnderlineStyle::Single => "line",
                UnderlineStyle::Double => "double-line",
                UnderlineStyle::Curly => "wave",
                UnderlineStyle::Dotted => "dotted",
                UnderlineStyle::Dashed => "dashed",
            };

            match (style_str, underline_color) {
                ("", _) => {}
                ("line", None) => parts.push(":underline t".to_string()),
                (s, None) => parts.push(format!(":underline (:style {})", s)),
                ("line", Some(color)) => {
                    if let Some(color_str) = Self::color_to_string_static(color) {
                        parts.push(format!(":underline (:color \"{}\")", color_str));
                    } else {
                        parts.push(":underline t".to_string());
                    }
                }
                (s, Some(color)) => {
                    if let Some(color_str) = Self::color_to_string_static(color) {
                        parts.push(format!(
                            ":underline (:color \"{}\" :style {})",
                            color_str, s
                        ));
                    } else {
                        parts.push(format!(":underline (:style {})", s));
                    }
                }
            }
        }

        if attrs.contains(CellAttrs::STRIKE) {
            parts.push(":strike-through t".to_string());
        }
        if attrs.contains(CellAttrs::REVERSE) {
            parts.push(":inverse-video t".to_string());
        }
        if attrs.contains(CellAttrs::DIM) && !attrs.contains(CellAttrs::BOLD) {
            parts.push(":weight light".to_string());
        }
        if attrs.contains(CellAttrs::CONCEAL) {
            if let Some(bg_str) = Self::color_to_string_static(bg) {
                // Hide text by making foreground match background
                parts.push(format!(":foreground \"{}\"", bg_str));
            }
        }

        parts.join(" ")
    }

    fn color_to_string_static(color: &Color) -> Option<String> {
        match color {
            Color::Default => None,
            Color::Indexed(idx) => {
                let i = *idx as i32;
                if i < 16 {
                    // Use idx:N format so parse_face_string resolves via
                    // vtermrs--get-color (Emacs palette), ensuring consistency
                    // with the overlay path and the user's terminal theme.
                    Some(format!("idx:{}", i))
                } else if i < 232 {
                    let idx = i - 16;
                    let r = idx / 36;
                    let g = (idx % 36) / 6;
                    let b = idx % 6;
                    Some(format!(
                        "#{:02X}{:02X}{:02X}",
                        if r == 0 { 0 } else { 55 + r * 40 },
                        if g == 0 { 0 } else { 55 + g * 40 },
                        if b == 0 { 0 } else { 55 + b * 40 }
                    ))
                } else {
                    let gray = 8 + (i - 232) * 10;
                    Some(format!("#{:02X}{:02X}{:02X}", gray, gray, gray))
                }
            }
            Color::Rgb(r, g, b) => Some(format!("#{:02X}{:02X}{:02X}", r, g, b)),
        }
    }

    fn simple_hash(s: &str) -> u64 {
        let mut hash: u64 = 5381;
        for byte in s.bytes() {
            hash = hash.wrapping_mul(33).wrapping_add(byte as u64);
        }
        hash
    }

    pub fn render_cells_to_hash(&self, cells: &[Cell]) -> RowHash {
        Self::render_cells_to_hash_static(cells)
    }

    pub fn render_cells_to_hash_static(cells: &[Cell]) -> RowHash {
        let result = cells_to_text_and_spans(cells, None);
        let full_row_len = result.text.len();

        // Preserve trailing spaces that have non-default background color.
        // Alt-screen apps (vim, htop) use background-colored spaces to fill rows.
        let text_end = result.text.trim_end().len();
        let non_default_bg_spans = result
            .spans
            .iter()
            .filter(|span| !matches!(span.bg, Color::Default));
        let bg_start = non_default_bg_spans.clone().map(|s| s.start).min().unwrap_or(full_row_len);
        let bg_end = non_default_bg_spans.map(|s| s.end).max().unwrap_or(0);
        let trimmed_len = text_end.max(bg_end).min(full_row_len);

        // Check if non-default bg fills the ENTIRE row (from column 0 to end).
        // Partial bg that only reaches the end (e.g., autocomplete BCE from mid-row)
        // must NOT extend — only full-row bg fills (vim/htop status bars) should.
        let bg_fills_to_end = bg_start == 0 && bg_end >= full_row_len && full_row_len > 0;
        let content_trimmed = result.text[..trimmed_len].to_string();

        let spans: Vec<(usize, usize, String)> = result
            .spans
            .iter()
            .filter_map(|span| {
                let face_str = Self::build_face_string_with_underline(
                    &span.fg,
                    &span.bg,
                    &span.attrs,
                    &span.underline_style,
                    &span.underline_color,
                );
                if face_str.is_empty() || span.start >= trimmed_len {
                    None
                } else {
                    let end = span.end.min(trimmed_len);
                    if span.start < end {
                        Some((span.start, end, face_str))
                    } else {
                        None
                    }
                }
            })
            .collect();

        let hash = Self::simple_hash(&content_trimmed);

        RowHash {
            hash,
            content: content_trimmed,
            spans,
            bg_fills_to_end,
        }
    }

    pub fn prerender_scrollback_line(
        &self,
        cells: &[Cell],
    ) -> (String, Vec<(usize, usize, String)>) {
        let result = cells_to_text_and_spans(cells, None);

        let trimmed_len = result.text.trim_end().len();
        let content_trimmed = result.text[..trimmed_len].to_string();

        let spans: Vec<(usize, usize, String)> = result
            .spans
            .iter()
            .filter_map(|span| {
                let face_str = Self::build_face_string_with_underline(
                    &span.fg,
                    &span.bg,
                    &span.attrs,
                    &span.underline_style,
                    &span.underline_color,
                );
                if face_str.is_empty() || span.start >= trimmed_len {
                    None
                } else {
                    let end = span.end.min(trimmed_len);
                    if span.start < end {
                        Some((span.start, end, face_str))
                    } else {
                        None
                    }
                }
            })
            .collect();

        (content_trimmed, spans)
    }

    pub fn prerender_frame(&self, backend: &dyn VtBackend) -> PrerenderedFrame {
        let rows = backend.get_rows();
        let cols = backend.get_cols();
        let cursor = backend.get_cursor();

        let all_rows = backend.get_screen_rows_batch(0, rows);

        // Parallel: compute row hashes for all rows concurrently
        let row_hashes: Vec<RowHash> = all_rows
            .par_iter()
            .map(|row_cells| Self::render_cells_to_hash_static(row_cells))
            .collect();

        // Sequential: merge results (must maintain order)
        let mut text = String::with_capacity((rows as usize) * (cols as usize + 1));
        let mut spans: Vec<(usize, usize, String)> = Vec::new();
        let mut pos = 0usize;

        for (row_idx, row_hash) in row_hashes.iter().enumerate() {
            let row_span_start = spans.len();
            for (start, end, face_str) in &row_hash.spans {
                spans.push((pos + start, pos + end, face_str.clone()));
            }

            text.push_str(&row_hash.content);
            pos += row_hash.content.len();
            if row_idx < rows as usize - 1 {
                text.push('\n');
                pos += 1;

                // Extend the last overlay with :background on this row to cover
                // the '\n' character.  This makes Emacs's `:extend t` fill the
                // EOL area with the row's background color (needed for htop etc.).
                // Only extend when the bg originally filled to the full terminal
                // row width — partial bg segments (like htop's "I/O" label) must
                // NOT extend to the window edge.
                if row_hash.bg_fills_to_end && self.alt_screen {
                    if let Some(last_bg) = spans[row_span_start..]
                        .iter_mut()
                        .rev()
                        .find(|(_, _, face)| face.contains(":background"))
                    {
                        last_bg.1 = pos; // end now includes the '\n'
                    }
                }
            }
        }

        PrerenderedFrame {
            text,
            spans,
            cursor: (cursor.row, cursor.col),
            rows,
            cols,
        }
    }

    pub fn render_row_to_hash(&self, backend: &dyn VtBackend, row: i32) -> RowHash {
        let cols = backend.get_cols();
        let row_cells = if row >= 0 {
            let batch = backend.get_screen_rows_batch(row as u16, row as u16 + 1);
            if batch.is_empty() {
                vec![Cell::new(' '); cols as usize]
            } else {
                batch[0].clone()
            }
        } else {
            backend.get_screen_line(row as u16)
        };
        self.render_cells_to_hash(&row_cells)
    }

    pub(crate) fn prerender_diff(
        &mut self,
        backend: &dyn VtBackend,
        damage: &DamageRegion,
    ) -> Vec<(i32, RowHash)> {
        let rows = backend.get_rows();
        let start_row = damage.start_row.min(rows) as i32;
        let end_row = damage.end_row.min(rows) as i32;

        if self.prev_rows.len() != rows as usize {
            self.prev_rows.resize(rows as usize, None);
        }

        if end_row <= start_row {
            return Vec::new();
        }

        let batch_rows = backend.get_screen_rows_batch(start_row as u16, end_row as u16);

        // Parallel: compute hashes for all damaged rows
        let new_hashes: Vec<(i32, RowHash)> = batch_rows
            .par_iter()
            .enumerate()
            .map(|(idx, row_cells)| {
                let row = start_row + idx as i32;
                let hash = Self::render_cells_to_hash_static(row_cells);
                (row, hash)
            })
            .collect();

        // Sequential: filter changed rows and update cache
        let mut changed_rows = Vec::new();
        for (row, new_hash) in new_hashes {
            let needs_update = match &self.prev_rows[row as usize] {
                Some(prev) => prev.hash != new_hash.hash || prev.content != new_hash.content,
                None => true,
            };

            if needs_update {
                changed_rows.push((row, new_hash.clone()));
                self.prev_rows[row as usize] = Some(new_hash);
            }
        }

        changed_rows
    }

    pub fn render_diff_and_flush_with_scrollback(
        &mut self,
        env: &Env,
        backend: &dyn VtBackend,
        scrollback: &RingScrollback,
        damage: &DamageRegion,
    ) -> Result<()> {
        let height = backend.get_rows() as i64;
        let cols = backend.get_cols();
        let cursor = backend.get_cursor();

        // Resize: screen-only refresh + cooldown to suppress scrollback full resync
        if self.resize_pending && self.initialized {
            self.resize_render_count += 1;
            self.needs_full_rebuild = false;
            self.sb_pending = 0;
            if self.resize_render_count == 1 {
                self.resize_screen_diff_mode(env, backend, height, cursor)?;
                return Ok(());
            }
            if self.resize_render_count > 20 {
                self.resize_pending = false;
            }
            // Fall through to normal row-diff (with sb_pending suppressed)
        }

        // Fix #21: On alt-screen transitions, prev_rows is stale.
        if self.needs_full_rebuild && self.initialized {
            self.needs_full_rebuild = false;
            self.full_resync_with_scrollback(env, backend, scrollback, height, cols, cursor)?;
            self.place_image_overlays(env, backend)?;
            self.adjust_cursor(env, cursor)?;
            return Ok(());
        }

        if !self.initialized {
            self.linenum = height;
            self.sb_current = 0;
            env.call("erase-buffer", [])?;
            env.call("vtermrs--remove-overlays", [])?;
            self.refresh_lines(env, backend, 0, height as i32, cols)?;
            self.initialized = true;
        }

        if !self.alt_screen && self.sb_pending > 0 {
            // Incremental scrollback: insert placeholder lines before the screen
            // area instead of erase-buffer + full rebuild, avoiding visible flicker.
            let pending = self.sb_pending;
            self.sb_pending = 0;

            let screen_start_line = self.sb_current + 1;
            self.goto_line(env, screen_start_line)?;
            let insert_pos: i64 = env.call("line-beginning-position", [])?.into_rust()?;
            env.call("goto-char", [insert_pos.into_lisp(env)?])?;

            let placeholder = "\n".repeat(pending as usize);
            env.call("insert", [placeholder.as_str().into_lisp(env)?])?;

            self.sb_current += pending;
            self.linenum = self.sb_current + height;
            self.prev_rows.clear();

            let win = env.call("get-buffer-window", [env.call("current-buffer", [])?])?;
            if win.is_not_nil() {
                let new_screen_start = self.sb_current + 1;
                self.goto_line(env, new_screen_start)?;
                let pos = env.call("point", [])?;
                env.call("set-window-start", [win, pos])?;
            }
            // Fall through to row-diff below.
        }

        let changed_rows = self.prerender_diff(backend, damage);

        if changed_rows.is_empty() {
            self.adjust_cursor(env, cursor)?;
            return Ok(());
        }

        for (row, row_hash) in &changed_rows {
            let linenr = self.row_to_linenr(*row);
            self.goto_line(env, linenr)?;

            let line_start: i64 = env.call("point", [])?.into_rust()?;
            let line_end = env.call("line-end-position", [])?;
            env.call("vtermrs--remove-overlays", [line_start.into_lisp(env)?, line_end])?;
            env.call("delete-region", [line_start.into_lisp(env)?, line_end])?;

            env.call("insert", [row_hash.content.as_str().into_lisp(env)?])?;

            // Span positions are byte offsets; Emacs overlay positions are character-based
            let has_multibyte = row_hash.content.len() != row_hash.content.chars().count();

            for (start, end, face_str) in &row_hash.spans {
                if !face_str.is_empty() {
                    let (cs, ce) = if has_multibyte {
                        (
                            byte_to_char_pos(&row_hash.content, *start),
                            byte_to_char_pos(&row_hash.content, *end),
                        )
                    } else {
                        (*start, *end)
                    };
                    let span_start = line_start + cs as i64;
                    let span_end = line_start + ce as i64;
                    let face = self.parse_face_string(env, face_str)?;
                    if face.is_not_nil() {
                        let overlay = env.call(
                            "make-overlay",
                            [span_start.into_lisp(env)?, span_end.into_lisp(env)?],
                        )?;
                        env.call("overlay-put", [overlay, env.intern("face")?, face])?;
                    }
                }
            }
        }

        self.adjust_cursor(env, cursor)?;
        self.last_cursor = cursor;

        self.place_kitty_overlays(env, backend)?;
        Ok(())
    }

    fn parse_face_string<'a>(&self, env: &'a Env, face_str: &str) -> Result<Value<'a>> {
        let mut props: Vec<Value> = Vec::new();

        let parts: Vec<&str> = face_str.split_whitespace().collect();
        let mut i = 0;
        while i < parts.len() {
            match parts[i] {
                ":foreground" | ":background" => {
                    if i + 1 < parts.len() {
                        let key = env.intern(parts[i])?;
                        let val_str = parts[i + 1].trim_matches('"');
                        if val_str.starts_with("idx:") {
                            let idx: i64 = val_str[4..].parse().unwrap_or(0);
                            let args = env.call("list", &[])?;
                            let color =
                                env.call("vtermrs--get-color", [idx.into_lisp(env)?, args])?;
                            if color.is_not_nil() {
                                props.push(key);
                                props.push(color);
                            }
                        } else {
                            props.push(key);
                            props.push(val_str.into_lisp(env)?);
                        }
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                ":weight" => {
                    if i + 1 < parts.len() {
                        props.push(env.intern(":weight")?);
                        props.push(env.intern(parts[i + 1])?);
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                ":slant" => {
                    if i + 1 < parts.len() {
                        props.push(env.intern(":slant")?);
                        props.push(env.intern(parts[i + 1])?);
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                ":underline" => {
                    if i + 1 < parts.len() {
                        if parts[i + 1] == "t" {
                            props.push(env.intern(":underline")?);
                            props.push(env.intern("t")?);
                            i += 2;
                        } else if parts[i + 1].starts_with('(') {
                            // Complex underline spec: (:style wave), (:color "#FF" :style wave)
                            // Collect tokens until closing paren
                            let mut j = i + 1;
                            while j < parts.len() {
                                if parts[j].ends_with(')') {
                                    break;
                                }
                                j += 1;
                            }
                            // Parse inner spec
                            let mut ul_props: Vec<Value> = Vec::new();
                            let mut k = i + 1;
                            while k <= j && k < parts.len() {
                                let token = parts[k].trim_matches(|c| c == '(' || c == ')');
                                match token {
                                    ":style" => {
                                        if k + 1 <= j && k + 1 < parts.len() {
                                            let style = parts[k + 1].trim_end_matches(')');
                                            ul_props.push(env.intern(":style")?);
                                            ul_props.push(env.intern(style)?);
                                            k += 2;
                                        } else {
                                            k += 1;
                                        }
                                    }
                                    ":color" => {
                                        if k + 1 <= j && k + 1 < parts.len() {
                                            let color = parts[k + 1]
                                                .trim_matches('"')
                                                .trim_end_matches(')');
                                            ul_props.push(env.intern(":color")?);
                                            ul_props.push(color.into_lisp(env)?);
                                            k += 2;
                                        } else {
                                            k += 1;
                                        }
                                    }
                                    _ => k += 1,
                                }
                            }
                            if !ul_props.is_empty() {
                                props.push(env.intern(":underline")?);
                                props.push(env.call("list", &ul_props)?);
                            }
                            i = j + 1;
                        } else {
                            i += 1;
                        }
                    } else {
                        i += 1;
                    }
                }
                ":strike-through" | ":inverse-video" | ":extend" => {
                    if i + 1 < parts.len() && parts[i + 1] == "t" {
                        props.push(env.intern(parts[i])?);
                        props.push(env.intern("t")?);
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                _ => i += 1,
            }
        }

        if props.is_empty() {
            return env.intern("nil");
        }

        env.call("list", &props)
    }

    pub fn clear_row_cache(&mut self) {
        self.prev_rows.clear();
    }

    fn compute_text_diff(old: &str, new: &str) -> Vec<TextOp> {
        if old == new {
            return Vec::new();
        }

        let diff = TextDiff::from_chars(old, new);
        let mut ops = Vec::new();
        let mut old_pos = 0usize;

        for change in diff.iter_all_changes() {
            match change.tag() {
                ChangeTag::Equal => {
                    old_pos += change.value().len();
                }
                ChangeTag::Delete => {
                    let len = change.value().len();
                    ops.push(TextOp::Delete {
                        start: old_pos,
                        end: old_pos + len,
                    });
                    old_pos += len;
                }
                ChangeTag::Insert => {
                    ops.push(TextOp::Insert {
                        offset: old_pos,
                        text: change.value().to_string(),
                    });
                }
            }
        }

        Self::merge_text_ops(ops)
    }

    fn merge_text_ops(ops: Vec<TextOp>) -> Vec<TextOp> {
        if ops.is_empty() {
            return ops;
        }

        let mut merged = Vec::with_capacity(ops.len());
        let mut iter = ops.into_iter().peekable();

        while let Some(op) = iter.next() {
            match op {
                TextOp::Delete { start, end } => {
                    let mut current_end = end;
                    while let Some(TextOp::Delete {
                        start: next_start,
                        end: next_end,
                    }) = iter.peek()
                    {
                        if *next_start == current_end {
                            current_end = *next_end;
                            iter.next();
                        } else {
                            break;
                        }
                    }
                    merged.push(TextOp::Delete {
                        start,
                        end: current_end,
                    });
                }
                TextOp::Insert { offset, text } => {
                    let mut current_text = text;
                    while let Some(TextOp::Insert {
                        offset: next_offset,
                        text: next_text,
                    }) = iter.peek()
                    {
                        if *next_offset == offset {
                            current_text.push_str(next_text);
                            iter.next();
                        } else {
                            break;
                        }
                    }
                    merged.push(TextOp::Insert {
                        offset,
                        text: current_text,
                    });
                }
            }
        }

        merged
    }

    fn adjust_position_after_text_ops(pos: usize, text_ops: &[TextOp]) -> usize {
        let mut adjusted = pos as isize;

        for op in text_ops {
            match op {
                TextOp::Delete { start, end } => {
                    if pos >= *end {
                        adjusted -= (*end - *start) as isize;
                    } else if pos > *start {
                        adjusted -= (pos - *start) as isize;
                    }
                }
                TextOp::Insert { offset, text } => {
                    if pos >= *offset {
                        adjusted += text.len() as isize;
                    }
                }
            }
        }

        adjusted.max(0) as usize
    }

    fn compute_span_diff(
        old_spans: &[(usize, usize, String)],
        new_spans: &[(usize, usize, String)],
        text_ops: &[TextOp],
    ) -> Vec<OverlayOp> {
        let mut ops = Vec::new();

        // For each old span, check if it survives text ops and still matches a new span.
        // Remove ops use ORIGINAL (pre-text-op) positions since overlays are removed
        // before text operations are applied.
        for (orig_start, orig_end, face) in old_spans {
            let adj_start = Self::adjust_position_after_text_ops(*orig_start, text_ops);
            let adj_end = Self::adjust_position_after_text_ops(*orig_end, text_ops);

            // Skip spans collapsed/destroyed by text ops
            if adj_start >= adj_end {
                continue;
            }

            let still_exists = new_spans
                .iter()
                .any(|(ns, ne, nf)| *ns == adj_start && *ne == adj_end && nf == face);
            if !still_exists {
                ops.push(OverlayOp::Remove {
                    start: *orig_start,
                    end: *orig_end,
                });
            }
        }

        // Build adjusted old spans for comparison on the Add side
        let adjusted_old: Vec<(usize, usize, &String)> = old_spans
            .iter()
            .map(|(start, end, face)| {
                let adj_start = Self::adjust_position_after_text_ops(*start, text_ops);
                let adj_end = Self::adjust_position_after_text_ops(*end, text_ops);
                (adj_start, adj_end, face)
            })
            .filter(|(start, end, _)| start < end)
            .collect();

        // Add ops use post-text-op positions since overlays are added
        // after text operations are applied.
        for (start, end, face) in new_spans {
            let already_exists = adjusted_old
                .iter()
                .any(|(os, oe, of)| *os == *start && *oe == *end && **of == *face);
            if !already_exists {
                ops.push(OverlayOp::Add {
                    start: *start,
                    end: *end,
                    face: face.clone(),
                });
            }
        }

        ops
    }

    fn compute_char_diff(prev: &RowHash, curr: &RowHash) -> CharDiff {
        let text_ops = Self::compute_text_diff(&prev.content, &curr.content);
        let overlay_ops = Self::compute_span_diff(&prev.spans, &curr.spans, &text_ops);

        CharDiff {
            text_ops,
            overlay_ops,
        }
    }

    fn compute_row_diff(&self, prev: &RowHash, curr: &RowHash) -> RowDiff {
        if prev.content != curr.content {
            return RowDiff::ContentChanged(curr.clone());
        }

        if prev.spans == curr.spans {
            return RowDiff::Unchanged;
        }

        let mut removed = Vec::new();
        let mut added = Vec::new();

        for old_span in &prev.spans {
            if !curr
                .spans
                .iter()
                .any(|s| s.0 == old_span.0 && s.1 == old_span.1 && s.2 == old_span.2)
            {
                removed.push((old_span.0, old_span.1));
            }
        }

        for new_span in &curr.spans {
            if !prev
                .spans
                .iter()
                .any(|s| s.0 == new_span.0 && s.1 == new_span.1 && s.2 == new_span.2)
            {
                added.push(new_span.clone());
            }
        }

        if removed.is_empty() && added.is_empty() {
            RowDiff::Unchanged
        } else {
            RowDiff::SpansChanged { removed, added }
        }
    }

    pub fn render_char_diff_and_flush_with_scrollback(
        &mut self,
        env: &Env,
        backend: &dyn VtBackend,
        scrollback: &RingScrollback,
        damage: &DamageRegion,
    ) -> Result<()> {
        let height = backend.get_rows() as i64;
        let cols = backend.get_cols();
        let cursor = backend.get_cursor();

        // Resize: screen-only refresh + cooldown to suppress scrollback full resync.
        // First render rebuilds buffer; subsequent renders suppress sb_pending until cooldown expires.
        if self.resize_pending && self.initialized {
            self.resize_render_count += 1;
            self.needs_full_rebuild = false;
            self.sb_pending = 0;
            if self.resize_render_count == 1 {
                // First render after resize: rebuild buffer with screen rows only
                self.resize_screen_diff_mode(env, backend, height, cursor)?;
                return Ok(());
            }
            if self.resize_render_count > 20 {
                self.resize_pending = false;
            }
            // Fall through to normal char-diff (with sb_pending suppressed)
        }

        // Fix #21: On alt-screen transitions, prev_rows is stale.
        // Force a full resync so the buffer and prev_rows are rebuilt.
        if self.needs_full_rebuild && self.initialized {
            self.needs_full_rebuild = false;
            self.full_resync_with_scrollback(env, backend, scrollback, height, cols, cursor)?;
            self.place_image_overlays(env, backend)?;
            self.adjust_cursor(env, cursor)?;
            return Ok(());
        }

        if !self.initialized {
            self.linenum = height;
            self.sb_current = 0;
            env.call("erase-buffer", [])?;
            env.call("vtermrs--remove-overlays", [])?;

            // Render initial content using trimmed text — consistent with prev_rows
            // so that subsequent char-diffs apply correctly to the buffer.
            let rows = backend.get_rows();
            self.prev_rows.resize(rows as usize, None);
            let all_rows = backend.get_screen_rows_batch(0, rows);

            for (row_idx, row_cells) in all_rows.iter().enumerate() {
                let hash = Self::render_cells_to_hash_static(row_cells);

                let start_pos: i64 = env.call("point", [])?.into_rust()?;
                env.call("insert", [hash.content.as_str().into_lisp(env)?])?;

                // Create overlays matching char-diff format
                let has_mb = hash.content.len() != hash.content.chars().count();
                let mut last_bg_overlay: Option<Value> = None;
                for (s, e, face_str) in &hash.spans {
                    if !face_str.is_empty() {
                        let (cs, ce) = if has_mb {
                            (
                                byte_to_char_pos(&hash.content, *s),
                                byte_to_char_pos(&hash.content, *e),
                            )
                        } else {
                            (*s, *e)
                        };
                        let span_start = start_pos + cs as i64;
                        let span_end = start_pos + ce as i64;
                        let face_val = self.parse_face_string(env, face_str)?;
                        if face_val.is_not_nil() {
                            let overlay = env.call(
                                "make-overlay",
                                [span_start.into_lisp(env)?, span_end.into_lisp(env)?],
                            )?;
                            env.call("overlay-put", [overlay, env.intern("face")?, face_val])?;
                            if face_str.contains(":background") && hash.bg_fills_to_end && self.alt_screen {
                                last_bg_overlay = Some(overlay);
                            }
                        }
                    }
                }

                if (row_idx as i32) < rows as i32 - 1 {
                    let line_content_end: i64 = env.call("point", [])?.into_rust()?;
                    env.call("insert", ["\n".into_lisp(env)?])?;
                    if let Some(ov) = last_bg_overlay {
                        self.extend_overlay_for_newline(env, ov, line_content_end)?;
                    }
                }

                self.prev_rows[row_idx] = Some(hash);
            }

            self.initialized = true;
            self.adjust_cursor(env, cursor)?;
            self.last_cursor = cursor;
            return Ok(());
        }

        if !self.alt_screen && self.sb_pending > 0 {
            // Incremental scrollback: insert placeholder lines before the screen
            // area instead of erase-buffer + full rebuild, avoiding visible flicker.
            let pending = self.sb_pending;
            self.sb_pending = 0;

            let screen_start_line = self.sb_current + 1;
            self.goto_line(env, screen_start_line)?;
            let insert_pos: i64 = env.call("line-beginning-position", [])?.into_rust()?;
            env.call("goto-char", [insert_pos.into_lisp(env)?])?;

            // Insert sb_pending empty lines as scrollback placeholders (off-screen).
            // Content is stale but invisible; full rebuild syncs it when user scrolls up.
            let placeholder = "\n".repeat(pending as usize);
            env.call("insert", [placeholder.as_str().into_lisp(env)?])?;

            self.sb_current += pending;
            self.linenum = self.sb_current + height;

            // Force char-diff to update all screen rows (content shifted).
            self.prev_rows.clear();

            // Ensure window shows screen area, not scrollback.
            let win = env.call("get-buffer-window", [env.call("current-buffer", [])?])?;
            if win.is_not_nil() {
                let new_screen_start = self.sb_current + 1;
                self.goto_line(env, new_screen_start)?;
                let pos = env.call("point", [])?;
                env.call("set-window-start", [win, pos])?;
            }

            // Fall through to normal char-diff below (prev_rows cleared → full diff).
        }

        let rows = backend.get_rows();
        let (start_row, end_row) = (
            damage.start_row.min(rows) as i32,
            damage.end_row.min(rows) as i32,
        );

        if self.prev_rows.len() != rows as usize {
            self.prev_rows.resize(rows as usize, None);
        }

        // Note: image overlay protection was removed because screen_row stores
        // a 1-indexed buffer line (from place_image_overlays) while the char-diff
        // loop uses 0-based screen row indices — they never correctly correspond
        // when scrollback exists.  Image overlays are recreated by
        // place_image_overlays at the end of each render, so any narrowing
        // from char-diff's delete-region/insert is harmless.

        let mut needs_resync = false;
        for row in start_row..end_row {
            let new_hash = self.render_row_to_hash(backend, row);

            // Capture old content for byte-to-char conversion before borrowing prev_rows
            let old_content: Option<String> = self.prev_rows[row as usize]
                .as_ref()
                .map(|h| h.content.clone());

            let char_diff = match &self.prev_rows[row as usize] {
                Some(prev) => Self::compute_char_diff(prev, &new_hash),
                None => CharDiff {
                    text_ops: vec![TextOp::Insert {
                        offset: 0,
                        text: new_hash.content.clone(),
                    }],
                    overlay_ops: new_hash
                        .spans
                        .iter()
                        .map(|(s, e, f): &(usize, usize, String)| OverlayOp::Add {
                            start: *s,
                            end: *e,
                            face: f.clone(),
                        })
                        .collect(),
                },
            };

            if char_diff.text_ops.is_empty() && char_diff.overlay_ops.is_empty() {
                self.prev_rows[row as usize] = Some(new_hash);
                continue;
            }

            // Byte-to-char conversion for Emacs overlay/buffer positions.
            // Internal diff uses byte offsets; Emacs uses character positions.
            let old_has_mb = old_content
                .as_ref()
                .map_or(false, |c| c.len() != c.chars().count());
            let new_has_mb = new_hash.content.len() != new_hash.content.chars().count();

            let linenr = self.row_to_linenr(row);
            self.goto_line(env, linenr)?;
            let line_start: i64 = env.call("point", [])?.into_rust()?;
            let point_max: i64 = env.call("point-max", [])?.into_rust()?;
            if line_start > point_max {
                needs_resync = true;
                break;
            }

            // For rows with multi-byte characters or alt-screen apps, use full row
            // replacement instead of complex char-diff. The char-diff offset tracking
            // is fragile with byte/char/display-width mismatches and alt-screen apps
            // redraw entire rows frequently, so full replacement is both correct and fast.
            if old_has_mb || new_has_mb || self.alt_screen {
                let line_end: i64 = env.call("line-end-position", [])?.into_rust()?;
                let line_end = line_end.min(point_max);
                // Remove overlays, delete old text, insert new text
                env.call("vtermrs--remove-overlays", [line_start.into_lisp(env)?, line_end.into_lisp(env)?])?;
                if line_start < line_end {
                    env.call("delete-region", [line_start.into_lisp(env)?, line_end.into_lisp(env)?])?;
                }
                env.call("goto-char", [line_start.into_lisp(env)?])?;
                env.call("insert", [new_hash.content.as_str().into_lisp(env)?])?;
                // Add new overlays with byte-to-char conversion
                let new_line_end: i64 = env.call("line-end-position", [])?.into_rust()?;
                let mut last_bg_overlay: Option<Value> = None;
                for (s, e, face_str) in &new_hash.spans {
                    if !face_str.is_empty() && *s < new_hash.content.len() {
                        let se = (*e).min(new_hash.content.len());
                        if *s >= se {
                            continue;
                        }
                        let cs = byte_to_char_pos(&new_hash.content, *s);
                        let ce = byte_to_char_pos(&new_hash.content, se);
                        let span_start = (line_start + cs as i64).clamp(line_start, new_line_end);
                        let span_end = (line_start + ce as i64).clamp(line_start, new_line_end);
                        if span_start < span_end {
                            let face_val = self.parse_face_string(env, face_str)?;
                            if face_val.is_not_nil() {
                                let overlay = env.call(
                                    "make-overlay",
                                    [span_start.into_lisp(env)?, span_end.into_lisp(env)?],
                                )?;
                                env.call("overlay-put", [overlay, env.intern("face")?, face_val])?;
                                if face_str.contains(":background") && new_hash.bg_fills_to_end && self.alt_screen {
                                    last_bg_overlay = Some(overlay);
                                }
                            }
                        }
                    }
                }
                // Extend last bg overlay to cover \n (already in buffer)
                if row < rows as i32 - 1 {
                    if let Some(ov) = last_bg_overlay {
                        let line_content_end: i64 = env.call("line-end-position", [])?.into_rust()?;
                        self.extend_overlay_for_newline(env, ov, line_content_end)?;
                    }
                }
                self.prev_rows[row as usize] = Some(new_hash);
                continue;
            }

            // ASCII-only path: use fine-grained char-diff for efficiency

            // Phase 1: Remove overlays at original (pre-text-op) positions
            for op in &char_diff.overlay_ops {
                if let OverlayOp::Remove { start, end } = op {
                    let line_end: i64 = env.call("line-end-position", [])?.into_rust()?;
                    let line_end = line_end.min(point_max);
                    let span_start = (line_start + *start as i64).clamp(line_start, line_end);
                    let span_end = (line_start + *end as i64).clamp(line_start, line_end);
                    if span_start < span_end {
                        env.call(
                            "vtermrs--remove-overlays",
                            [span_start.into_lisp(env)?, span_end.into_lisp(env)?],
                        )?;
                    }
                }
            }

            // Phase 2: Apply text operations (ASCII-only, byte == char)
            let mut offset_adjustment: isize = 0;
            for op in &char_diff.text_ops {
                match op {
                    TextOp::Delete { start, end } => {
                        let line_end: i64 = env.call("line-end-position", [])?.into_rust()?;
                        let line_end = line_end.min(point_max);
                        let adj_start = (*start as isize + offset_adjustment).max(0) as i64;
                        let adj_end = (*end as isize + offset_adjustment).max(0) as i64;
                        let del_start = (line_start + adj_start).clamp(line_start, line_end);
                        let del_end = (line_start + adj_end).clamp(line_start, line_end);
                        if *start < *end && del_start >= del_end {
                            needs_resync = true;
                            break;
                        }
                        if del_start < del_end {
                            env.call(
                                "delete-region",
                                [del_start.into_lisp(env)?, del_end.into_lisp(env)?],
                            )?;
                        }
                        offset_adjustment -= (*end - *start) as isize;
                    }
                    TextOp::Insert { offset, text } => {
                        let line_end: i64 = env.call("line-end-position", [])?.into_rust()?;
                        let line_end = line_end.min(point_max);
                        let adj_offset = (*offset as isize + offset_adjustment).max(0) as i64;
                        let insert_pos = (line_start + adj_offset).clamp(line_start, line_end);
                        env.call("goto-char", [insert_pos.into_lisp(env)?])?;
                        env.call("insert", [text.as_str().into_lisp(env)?])?;
                        offset_adjustment += text.len() as isize;
                    }
                }
            }

            // Phase 3: Add overlays at new (post-text-op) positions (ASCII-only)
            let point_max_after_ops: i64 = env.call("point-max", [])?.into_rust()?;
            let mut last_bg_overlay: Option<Value> = None;
            for op in &char_diff.overlay_ops {
                if let OverlayOp::Add { start, end, face } = op {
                    if !face.is_empty() {
                        let line_end: i64 = env.call("line-end-position", [])?.into_rust()?;
                        let line_end = line_end.min(point_max_after_ops);
                        let span_start = (line_start + *start as i64).clamp(line_start, line_end);
                        let span_end = (line_start + *end as i64).clamp(line_start, line_end);
                        let face_val = self.parse_face_string(env, face)?;
                        if *start < *end && span_start >= span_end {
                            needs_resync = true;
                            break;
                        }
                        if face_val.is_not_nil() && span_start < span_end {
                            let overlay = env.call(
                                "make-overlay",
                                [span_start.into_lisp(env)?, span_end.into_lisp(env)?],
                            )?;
                            env.call("overlay-put", [overlay, env.intern("face")?, face_val])?;
                            if face.contains(":background") && new_hash.bg_fills_to_end && self.alt_screen {
                                last_bg_overlay = Some(overlay);
                            }
                        }
                    }
                }
            }
            // Extend last bg overlay to cover \n (already in buffer)
            if row < rows as i32 - 1 {
                if let Some(ov) = last_bg_overlay {
                    let line_content_end: i64 = env.call("line-end-position", [])?.into_rust()?;
                    self.extend_overlay_for_newline(env, ov, line_content_end)?;
                }
            }

            self.prev_rows[row as usize] = Some(new_hash);

            if needs_resync {
                break;
            }
        }

        if needs_resync {
            self.full_resync_with_scrollback(env, backend, scrollback, height, cols, cursor)?;
            self.place_kitty_overlays(env, backend)?;
            self.adjust_cursor(env, cursor)?;
            return Ok(());
        }

        // Place image overlays BEFORE cursor adjustment so display overlays
        // are in place when Emacs calculates the window scroll position.
        self.place_kitty_overlays(env, backend)?;
        self.adjust_cursor(env, cursor)?;
        self.last_cursor = cursor;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_text_diff_identical() {
        let ops = BatchRenderer::compute_text_diff("hello", "hello");
        assert!(ops.is_empty());
    }

    #[test]
    fn test_compute_text_diff_simple_insert() {
        let ops = BatchRenderer::compute_text_diff("helo", "hello");
        assert_eq!(ops.len(), 1);
        assert!(matches!(&ops[0], TextOp::Insert { offset: 3, text } if text == "l"));
    }

    #[test]
    fn test_compute_text_diff_simple_delete() {
        let ops = BatchRenderer::compute_text_diff("hello", "helo");
        assert_eq!(ops.len(), 1);
        assert!(matches!(&ops[0], TextOp::Delete { start: 3, end: 4 }));
    }

    #[test]
    fn test_compute_text_diff_replace_single_char() {
        let ops = BatchRenderer::compute_text_diff("cat", "bat");
        assert!(!ops.is_empty());
        let has_delete = ops.iter().any(|op| matches!(op, TextOp::Delete { .. }));
        let has_insert = ops
            .iter()
            .any(|op| matches!(op, TextOp::Insert { text, .. } if text == "b"));
        assert!(has_delete);
        assert!(has_insert);
    }

    #[test]
    fn test_compute_text_diff_progress_bar() {
        let old = "[====      ] 40%";
        let new = "[=====     ] 50%";
        let ops = BatchRenderer::compute_text_diff(old, new);
        assert!(!ops.is_empty());
        let has_insert = ops.iter().any(|op| matches!(op, TextOp::Insert { .. }));
        let has_delete = ops.iter().any(|op| matches!(op, TextOp::Delete { .. }));
        assert!(has_insert || has_delete);
    }

    #[test]
    fn test_compute_text_diff_unicode() {
        let old = "Hello 世界";
        let new = "Hello 世界!";
        let ops = BatchRenderer::compute_text_diff(old, new);
        assert_eq!(ops.len(), 1);
        assert!(matches!(&ops[0], TextOp::Insert { text, .. } if text == "!"));
    }

    #[test]
    fn test_compute_text_diff_unicode_replace() {
        let old = "안녕하세요";
        let new = "안녕하세용";
        let ops = BatchRenderer::compute_text_diff(old, new);
        assert!(!ops.is_empty());
    }

    #[test]
    fn test_compute_text_diff_empty_to_content() {
        let ops = BatchRenderer::compute_text_diff("", "hello");
        assert_eq!(ops.len(), 1);
        assert!(matches!(&ops[0], TextOp::Insert { offset: 0, text } if text == "hello"));
    }

    #[test]
    fn test_compute_text_diff_content_to_empty() {
        let ops = BatchRenderer::compute_text_diff("hello", "");
        assert_eq!(ops.len(), 1);
        assert!(matches!(&ops[0], TextOp::Delete { start: 0, end: 5 }));
    }

    #[test]
    fn test_compute_text_diff_middle_insert() {
        let ops = BatchRenderer::compute_text_diff("ac", "abc");
        assert_eq!(ops.len(), 1);
        assert!(matches!(&ops[0], TextOp::Insert { offset: 1, text } if text == "b"));
    }

    #[test]
    fn test_compute_text_diff_middle_delete() {
        let ops = BatchRenderer::compute_text_diff("abc", "ac");
        assert_eq!(ops.len(), 1);
        assert!(matches!(&ops[0], TextOp::Delete { start: 1, end: 2 }));
    }

    #[test]
    fn test_compute_text_diff_multiple_changes() {
        let old = "AAAA BBBB CCCC";
        let new = "AAAA XXXX CCCC";
        let ops = BatchRenderer::compute_text_diff(old, new);
        assert!(!ops.is_empty());
    }

    #[test]
    fn test_compute_text_diff_prefix_suffix_same() {
        let old = "prefix_middle_suffix";
        let new = "prefix_CHANGED_suffix";
        let ops = BatchRenderer::compute_text_diff(old, new);
        assert!(!ops.is_empty());
    }

    #[test]
    fn test_merge_text_ops_consecutive_deletes() {
        let ops = vec![
            TextOp::Delete { start: 0, end: 1 },
            TextOp::Delete { start: 1, end: 2 },
            TextOp::Delete { start: 2, end: 3 },
        ];
        let merged = BatchRenderer::merge_text_ops(ops);
        assert_eq!(merged.len(), 1);
        assert!(matches!(&merged[0], TextOp::Delete { start: 0, end: 3 }));
    }

    #[test]
    fn test_merge_text_ops_consecutive_inserts() {
        let ops = vec![
            TextOp::Insert {
                offset: 5,
                text: "a".to_string(),
            },
            TextOp::Insert {
                offset: 5,
                text: "b".to_string(),
            },
            TextOp::Insert {
                offset: 5,
                text: "c".to_string(),
            },
        ];
        let merged = BatchRenderer::merge_text_ops(ops);
        assert_eq!(merged.len(), 1);
        assert!(matches!(&merged[0], TextOp::Insert { offset: 5, text } if text == "abc"));
    }

    #[test]
    fn test_merge_text_ops_non_consecutive() {
        let ops = vec![
            TextOp::Delete { start: 0, end: 1 },
            TextOp::Delete { start: 5, end: 6 },
        ];
        let merged = BatchRenderer::merge_text_ops(ops);
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn test_adjust_position_no_ops() {
        let pos = BatchRenderer::adjust_position_after_text_ops(10, &[]);
        assert_eq!(pos, 10);
    }

    #[test]
    fn test_adjust_position_after_delete_before() {
        let ops = vec![TextOp::Delete { start: 0, end: 5 }];
        let pos = BatchRenderer::adjust_position_after_text_ops(10, &ops);
        assert_eq!(pos, 5);
    }

    #[test]
    fn test_adjust_position_after_delete_after() {
        let ops = vec![TextOp::Delete { start: 15, end: 20 }];
        let pos = BatchRenderer::adjust_position_after_text_ops(10, &ops);
        assert_eq!(pos, 10);
    }

    #[test]
    fn test_adjust_position_after_insert_before() {
        let ops = vec![TextOp::Insert {
            offset: 0,
            text: "hello".to_string(),
        }];
        let pos = BatchRenderer::adjust_position_after_text_ops(10, &ops);
        assert_eq!(pos, 15);
    }

    #[test]
    fn test_adjust_position_after_insert_after() {
        let ops = vec![TextOp::Insert {
            offset: 15,
            text: "hello".to_string(),
        }];
        let pos = BatchRenderer::adjust_position_after_text_ops(10, &ops);
        assert_eq!(pos, 10);
    }

    #[test]
    fn test_adjust_position_complex() {
        let ops = vec![
            TextOp::Delete { start: 0, end: 3 },
            TextOp::Insert {
                offset: 0,
                text: "XX".to_string(),
            },
        ];
        let pos = BatchRenderer::adjust_position_after_text_ops(10, &ops);
        assert_eq!(pos, 9);
    }

    #[test]
    fn test_compute_span_diff_no_change() {
        let old = vec![(0, 5, "bold".to_string())];
        let new = vec![(0, 5, "bold".to_string())];
        let ops = BatchRenderer::compute_span_diff(&old, &new, &[]);
        assert!(ops.is_empty());
    }

    #[test]
    fn test_compute_span_diff_add_span() {
        let old: Vec<(usize, usize, String)> = vec![];
        let new = vec![(0, 5, "bold".to_string())];
        let ops = BatchRenderer::compute_span_diff(&old, &new, &[]);
        assert_eq!(ops.len(), 1);
        assert!(matches!(&ops[0], OverlayOp::Add { start: 0, end: 5, face } if face == "bold"));
    }

    #[test]
    fn test_compute_span_diff_remove_span() {
        let old = vec![(0, 5, "bold".to_string())];
        let new: Vec<(usize, usize, String)> = vec![];
        let ops = BatchRenderer::compute_span_diff(&old, &new, &[]);
        assert_eq!(ops.len(), 1);
        assert!(matches!(&ops[0], OverlayOp::Remove { start: 0, end: 5 }));
    }

    #[test]
    fn test_compute_span_diff_change_face() {
        let old = vec![(0, 5, "bold".to_string())];
        let new = vec![(0, 5, "italic".to_string())];
        let ops = BatchRenderer::compute_span_diff(&old, &new, &[]);
        assert_eq!(ops.len(), 2);
    }

    #[test]
    fn test_compute_span_diff_with_text_delete() {
        let old = vec![(5, 10, "red".to_string())];
        let new = vec![(2, 7, "red".to_string())];
        let text_ops = vec![TextOp::Delete { start: 0, end: 3 }];
        let ops = BatchRenderer::compute_span_diff(&old, &new, &text_ops);
        assert!(ops.is_empty());
    }

    #[test]
    fn test_compute_span_diff_with_text_insert() {
        let old = vec![(0, 5, "blue".to_string())];
        let new = vec![(3, 8, "blue".to_string())];
        let text_ops = vec![TextOp::Insert {
            offset: 0,
            text: "XXX".to_string(),
        }];
        let ops = BatchRenderer::compute_span_diff(&old, &new, &text_ops);
        assert!(ops.is_empty());
    }

    #[test]
    fn test_compute_span_diff_span_deleted_by_text_change() {
        let old = vec![(2, 5, "green".to_string())];
        let new: Vec<(usize, usize, String)> = vec![];
        let text_ops = vec![TextOp::Delete { start: 0, end: 10 }];
        let ops = BatchRenderer::compute_span_diff(&old, &new, &text_ops);
        assert!(ops.is_empty());
    }

    #[test]
    fn test_compute_char_diff_text_only() {
        let prev = RowHash {
            hash: 0,
            content: "hello".to_string(),
            spans: vec![],
            bg_fills_to_end: false,
        };
        let curr = RowHash {
            hash: 1,
            content: "hello!".to_string(),
            spans: vec![],
            bg_fills_to_end: false,
        };
        let diff = BatchRenderer::compute_char_diff(&prev, &curr);
        assert!(!diff.text_ops.is_empty());
        assert!(diff.overlay_ops.is_empty());
    }

    #[test]
    fn test_compute_char_diff_spans_only() {
        let prev = RowHash {
            hash: 0,
            content: "hello".to_string(),
            spans: vec![],
            bg_fills_to_end: false,
        };
        let curr = RowHash {
            hash: 0,
            content: "hello".to_string(),
            spans: vec![(0, 5, "bold".to_string())],
            bg_fills_to_end: false,
        };
        let diff = BatchRenderer::compute_char_diff(&prev, &curr);
        assert!(diff.text_ops.is_empty());
        assert!(!diff.overlay_ops.is_empty());
    }

    #[test]
    fn test_compute_char_diff_both() {
        let prev = RowHash {
            hash: 0,
            content: "hello".to_string(),
            spans: vec![(0, 5, "red".to_string())],
            bg_fills_to_end: false,
        };
        let curr = RowHash {
            hash: 1,
            content: "hello world".to_string(),
            spans: vec![(0, 5, "red".to_string()), (6, 11, "blue".to_string())],
            bg_fills_to_end: false,
        };
        let diff = BatchRenderer::compute_char_diff(&prev, &curr);
        assert!(!diff.text_ops.is_empty());
        assert!(!diff.overlay_ops.is_empty());
    }

    #[test]
    fn test_compute_char_diff_progress_bar_scenario() {
        let prev = RowHash {
            hash: 0,
            content: "[####      ] 40%".to_string(),
            spans: vec![(1, 5, ":foreground \"green\"".to_string())],
            bg_fills_to_end: false,
        };
        let curr = RowHash {
            hash: 1,
            content: "[#####     ] 50%".to_string(),
            spans: vec![(1, 6, ":foreground \"green\"".to_string())],
            bg_fills_to_end: false,
        };
        let diff = BatchRenderer::compute_char_diff(&prev, &curr);
        assert!(!diff.text_ops.is_empty() || !diff.overlay_ops.is_empty());
    }

    #[test]
    fn test_compute_char_diff_cursor_movement() {
        let prev = RowHash {
            hash: 0,
            content: "command_".to_string(),
            spans: vec![],
            bg_fills_to_end: false,
        };
        let curr = RowHash {
            hash: 1,
            content: "command_x".to_string(),
            spans: vec![],
            bg_fills_to_end: false,
        };
        let diff = BatchRenderer::compute_char_diff(&prev, &curr);
        assert_eq!(diff.text_ops.len(), 1);
        assert!(matches!(&diff.text_ops[0], TextOp::Insert { offset: 8, text } if text == "x"));
    }

    #[test]
    fn test_compute_char_diff_backspace() {
        let prev = RowHash {
            hash: 0,
            content: "hello".to_string(),
            spans: vec![],
            bg_fills_to_end: false,
        };
        let curr = RowHash {
            hash: 1,
            content: "hell".to_string(),
            spans: vec![],
            bg_fills_to_end: false,
        };
        let diff = BatchRenderer::compute_char_diff(&prev, &curr);
        assert_eq!(diff.text_ops.len(), 1);
        assert!(matches!(
            &diff.text_ops[0],
            TextOp::Delete { start: 4, end: 5 }
        ));
    }

    #[test]
    fn test_compute_char_diff_multiple_spans_shift() {
        let prev = RowHash {
            hash: 0,
            content: "RED GREEN BLUE".to_string(),
            spans: vec![
                (0, 3, "red".to_string()),
                (4, 9, "green".to_string()),
                (10, 14, "blue".to_string()),
            ],
            bg_fills_to_end: false,
        };
        let curr = RowHash {
            hash: 1,
            content: "XRED GREEN BLUE".to_string(),
            spans: vec![
                (1, 4, "red".to_string()),
                (5, 10, "green".to_string()),
                (11, 15, "blue".to_string()),
            ],
            bg_fills_to_end: false,
        };
        let diff = BatchRenderer::compute_char_diff(&prev, &curr);
        assert!(!diff.text_ops.is_empty());
    }
}

#[cfg(test)]
mod empty_cell_tests {
    use super::*;
    use crate::backend::Cell;

    #[test]
    fn test_render_cells_with_leading_empty() {
        let renderer = BatchRenderer::new();

        // Create cells: 4 empty + "TEXT" + 2 empty
        let mut cells = Vec::new();
        for _ in 0..4 {
            cells.push(Cell {
                chars: ['\0'; 6],
                char_count: 0,
                width: 1,
                fg: Color::Default,
                bg: Color::Default,
                attrs: CellAttrs::empty(),
                underline_style: crate::backend::UnderlineStyle::None,
                underline_color: None,
            });
        }
        for c in "TEXT".chars() {
            cells.push(Cell {
                chars: {
                    let mut arr = ['\0'; 6];
                    arr[0] = c;
                    arr
                },
                char_count: 1,
                width: 1,
                fg: Color::Default,
                bg: Color::Default,
                attrs: CellAttrs::empty(),
                underline_style: crate::backend::UnderlineStyle::None,
                underline_color: None,
            });
        }
        for _ in 0..2 {
            cells.push(Cell {
                chars: ['\0'; 6],
                char_count: 0,
                width: 1,
                fg: Color::Default,
                bg: Color::Default,
                attrs: CellAttrs::empty(),
                underline_style: crate::backend::UnderlineStyle::None,
                underline_color: None,
            });
        }

        let row_hash = renderer.render_cells_to_hash(&cells);
        assert_eq!(
            row_hash.content, "    TEXT",
            "Leading spaces should be preserved"
        );
    }

    #[test]
    fn test_build_face_string_underline_single() {
        let face = BatchRenderer::build_face_string_with_underline(
            &Color::Default,
            &Color::Default,
            &CellAttrs::empty(),
            &UnderlineStyle::Single,
            &None,
        );
        assert_eq!(face, ":underline t");
    }

    #[test]
    fn test_build_face_string_underline_double() {
        let face = BatchRenderer::build_face_string_with_underline(
            &Color::Default,
            &Color::Default,
            &CellAttrs::empty(),
            &UnderlineStyle::Double,
            &None,
        );
        assert_eq!(face, ":underline (:style double-line)");
    }

    #[test]
    fn test_build_face_string_underline_curly() {
        let face = BatchRenderer::build_face_string_with_underline(
            &Color::Default,
            &Color::Default,
            &CellAttrs::empty(),
            &UnderlineStyle::Curly,
            &None,
        );
        assert_eq!(face, ":underline (:style wave)");
    }

    #[test]
    fn test_build_face_string_underline_dotted() {
        let face = BatchRenderer::build_face_string_with_underline(
            &Color::Default,
            &Color::Default,
            &CellAttrs::empty(),
            &UnderlineStyle::Dotted,
            &None,
        );
        assert_eq!(face, ":underline (:style dotted)");
    }

    #[test]
    fn test_build_face_string_underline_dashed() {
        let face = BatchRenderer::build_face_string_with_underline(
            &Color::Default,
            &Color::Default,
            &CellAttrs::empty(),
            &UnderlineStyle::Dashed,
            &None,
        );
        assert_eq!(face, ":underline (:style dashed)");
    }

    #[test]
    fn test_build_face_string_underline_with_color() {
        let face = BatchRenderer::build_face_string_with_underline(
            &Color::Default,
            &Color::Default,
            &CellAttrs::empty(),
            &UnderlineStyle::Single,
            &Some(Color::Rgb(255, 0, 0)),
        );
        assert_eq!(face, ":underline (:color \"#FF0000\")");
    }

    #[test]
    fn test_build_face_string_underline_curly_with_color() {
        let face = BatchRenderer::build_face_string_with_underline(
            &Color::Default,
            &Color::Default,
            &CellAttrs::empty(),
            &UnderlineStyle::Curly,
            &Some(Color::Rgb(255, 128, 0)),
        );
        assert_eq!(face, ":underline (:color \"#FF8000\" :style wave)");
    }

    #[test]
    fn test_build_face_string_underline_attr_fallback() {
        // When underline_style is None but UNDERLINE attr is set, should use Single
        let face = BatchRenderer::build_face_string_with_underline(
            &Color::Default,
            &Color::Default,
            &CellAttrs::UNDERLINE,
            &UnderlineStyle::None,
            &None,
        );
        assert_eq!(face, ":underline t");
    }

    #[test]
    fn test_build_face_string_combined_attrs_with_underline() {
        let face = BatchRenderer::build_face_string_with_underline(
            &Color::Rgb(255, 255, 255),
            &Color::Rgb(0, 0, 0),
            &CellAttrs::BOLD,
            &UnderlineStyle::Curly,
            &Some(Color::Rgb(255, 0, 0)),
        );
        assert!(face.contains(":foreground \"#FFFFFF\""));
        assert!(face.contains(":background \"#000000\""));
        assert!(face.contains(":weight bold"));
        assert!(face.contains(":underline (:color \"#FF0000\" :style wave)"));
    }

    #[test]
    fn test_render_cells_to_hash_with_underline_style() {
        let mut cells = Vec::new();

        for c in "normal".chars() {
            cells.push(Cell {
                chars: {
                    let mut arr = ['\0'; 6];
                    arr[0] = c;
                    arr
                },
                char_count: 1,
                width: 1,
                fg: Color::Default,
                bg: Color::Default,
                attrs: CellAttrs::empty(),
                underline_style: UnderlineStyle::None,
                underline_color: None,
            });
        }

        for c in "error".chars() {
            cells.push(Cell {
                chars: {
                    let mut arr = ['\0'; 6];
                    arr[0] = c;
                    arr
                },
                char_count: 1,
                width: 1,
                fg: Color::Default,
                bg: Color::Default,
                attrs: CellAttrs::empty(),
                underline_style: UnderlineStyle::Curly,
                underline_color: Some(Color::Rgb(255, 0, 0)),
            });
        }

        let row_hash = BatchRenderer::render_cells_to_hash_static(&cells);
        assert_eq!(row_hash.content, "normalerror");
        assert!(!row_hash.spans.is_empty());
        let error_span = row_hash
            .spans
            .iter()
            .find(|(start, end, _)| *start == 6 && *end == 11);
        assert!(error_span.is_some(), "Should have span for 'error' text");
        let (_, _, face) = error_span.unwrap();
        assert!(
            face.contains(":underline"),
            "Face should contain underline: {}",
            face
        );
        assert!(
            face.contains("wave"),
            "Face should contain wave style: {}",
            face
        );
        assert!(
            face.contains("#FF0000"),
            "Face should contain red color: {}",
            face
        );
    }
}

#[cfg(test)]
mod span_offset_tests {
    use super::*;
    use crate::backend::{Cell, Color};

    fn make_cell(ch: char, width: u8, fg: Color) -> Cell {
        let mut cell = Cell::new(ch);
        cell.width = width;
        cell.fg = fg;
        cell
    }

    fn make_continuation_cell() -> Cell {
        let mut cell = Cell::new('\0');
        cell.char_count = 0;
        cell.width = 0;
        cell
    }

    #[test]
    fn test_ascii_span_positions_are_byte_and_char_equal() {
        // For ASCII text, byte offsets == char offsets
        let cells = vec![
            make_cell('H', 1, Color::Rgb(255, 0, 0)),
            make_cell('i', 1, Color::Rgb(255, 0, 0)),
            make_cell('!', 1, Color::Default),
        ];
        let result = cells_to_text_and_spans(&cells, None);
        assert_eq!(result.text, "Hi!");
        assert_eq!(result.spans.len(), 2);
        // Red span: chars 0..2
        assert_eq!(result.spans[0].start, 0);
        assert_eq!(result.spans[0].end, 2);
        // Default span: chars 2..3
        assert_eq!(result.spans[1].start, 2);
        assert_eq!(result.spans[1].end, 3);
    }

    #[test]
    fn test_multibyte_span_positions_use_byte_offsets() {
        // With multi-byte chars, byte offsets diverge from char offsets.
        // The renderer's render_line_from_cells converts byte→char at overlay creation.
        let cells = vec![
            make_cell('한', 2, Color::Rgb(0, 255, 0)), // 3 bytes UTF-8
            make_continuation_cell(), // continuation cell (width=0), will be skipped
            make_cell('A', 1, Color::Default),
        ];
        let result = cells_to_text_and_spans(&cells, None);
        assert_eq!(result.text, "한A");
        assert_eq!(result.text.len(), 4); // 3 + 1 bytes
        assert_eq!(result.text.chars().count(), 2); // 2 characters

        assert_eq!(result.spans.len(), 2);
        // Green span: byte 0..3 (한 is 3 bytes)
        assert_eq!(result.spans[0].start, 0);
        assert_eq!(result.spans[0].end, 3);
        // Default span: byte 3..4
        assert_eq!(result.spans[1].start, 3);
        assert_eq!(result.spans[1].end, 4);

        // Verify the byte-to-char conversion that render_line_from_cells would do
        let has_multibyte = result.text.len() != result.text.chars().count();
        assert!(has_multibyte);

        let mut byte_to_char = std::collections::HashMap::new();
        let mut char_idx = 0usize;
        for (byte_idx, _) in result.text.char_indices() {
            byte_to_char.insert(byte_idx, char_idx);
            char_idx += 1;
        }
        byte_to_char.insert(result.text.len(), char_idx);

        // After conversion: green span should be chars 0..1, default span chars 1..2
        assert_eq!(*byte_to_char.get(&result.spans[0].start).unwrap(), 0);
        assert_eq!(*byte_to_char.get(&result.spans[0].end).unwrap(), 1);
        assert_eq!(*byte_to_char.get(&result.spans[1].start).unwrap(), 1);
        assert_eq!(*byte_to_char.get(&result.spans[1].end).unwrap(), 2);
    }

    #[test]
    fn test_korean_mixed_with_ascii_span_positions() {
        // Simulates: colored Korean dir name + default colon
        let cells = vec![
            make_cell('문', 2, Color::Rgb(0, 0, 255)), // 3 bytes
            make_continuation_cell(),                  // continuation
            make_cell('서', 2, Color::Rgb(0, 0, 255)), // 3 bytes
            make_continuation_cell(),                  // continuation
            make_cell(':', 1, Color::Default),
            make_cell('$', 1, Color::Default),
        ];
        let result = cells_to_text_and_spans(&cells, None);
        assert_eq!(result.text, "문서:$");
        assert_eq!(result.text.len(), 8); // 3+3+1+1 bytes
        assert_eq!(result.text.chars().count(), 4); // 4 characters

        assert_eq!(result.spans.len(), 2);
        // Blue span: bytes 0..6 (문서 = 6 bytes)
        assert_eq!(result.spans[0].start, 0);
        assert_eq!(result.spans[0].end, 6);
        // Default span: bytes 6..8
        assert_eq!(result.spans[1].start, 6);
        assert_eq!(result.spans[1].end, 8);

        // After byte→char conversion for overlay positions:
        let mut byte_to_char = std::collections::HashMap::new();
        let mut char_idx = 0usize;
        for (byte_idx, _) in result.text.char_indices() {
            byte_to_char.insert(byte_idx, char_idx);
            char_idx += 1;
        }
        byte_to_char.insert(result.text.len(), char_idx);

        // Blue span: chars 0..2, Default span: chars 2..4
        assert_eq!(*byte_to_char.get(&result.spans[0].start).unwrap(), 0);
        assert_eq!(*byte_to_char.get(&result.spans[0].end).unwrap(), 2);
        assert_eq!(*byte_to_char.get(&result.spans[1].start).unwrap(), 2);
        assert_eq!(*byte_to_char.get(&result.spans[1].end).unwrap(), 4);
    }

    #[test]
    fn test_byte_to_char_pos_helper() {
        // ASCII: byte == char
        assert_eq!(byte_to_char_pos("Hello", 0), 0);
        assert_eq!(byte_to_char_pos("Hello", 3), 3);
        assert_eq!(byte_to_char_pos("Hello", 5), 5);

        // Korean: 한 = 3 bytes, A = 1 byte → "한A" = 4 bytes, 2 chars
        let text = "한A";
        assert_eq!(byte_to_char_pos(text, 0), 0); // start
        assert_eq!(byte_to_char_pos(text, 3), 1); // after 한 (3 bytes) = char 1
        assert_eq!(byte_to_char_pos(text, 4), 2); // after A = char 2

        // Mixed: "문서:$" = 8 bytes, 4 chars
        let text2 = "문서:$";
        assert_eq!(byte_to_char_pos(text2, 0), 0);
        assert_eq!(byte_to_char_pos(text2, 3), 1); // after 문
        assert_eq!(byte_to_char_pos(text2, 6), 2); // after 서
        assert_eq!(byte_to_char_pos(text2, 7), 3); // after :
        assert_eq!(byte_to_char_pos(text2, 8), 4); // after $

        // Out of bounds: clamp to total char count
        assert_eq!(byte_to_char_pos("AB", 99), 2);
    }

    #[test]
    fn test_char_diff_text_ops_with_multibyte() {
        // Verify compute_text_diff produces byte-based ops (internal)
        // and that render_char_diff_and_flush_with_scrollback converts them
        let old = "한A";
        let new = "한B";
        let ops = BatchRenderer::compute_text_diff(old, new);

        // Should have one delete + one insert for the changed char
        assert!(!ops.is_empty());

        // The delete should be at byte offset 3 (after 한's 3 bytes)
        // and insert at byte offset 3
        let mut found_delete = false;
        let mut found_insert = false;
        for op in &ops {
            match op {
                TextOp::Delete { start, end } => {
                    assert_eq!(*start, 3); // byte offset of 'A' (after 한's 3 bytes)
                    assert_eq!(*end, 4); // byte offset after 'A'
                    found_delete = true;
                }
                TextOp::Insert { offset, text } => {
                    // old_pos advances past Delete before Insert, so offset=4
                    assert_eq!(*offset, 4); // byte offset after deleted 'A'
                    assert_eq!(text, "B");
                    found_insert = true;
                }
            }
        }
        assert!(found_delete, "Expected a Delete op");
        assert!(found_insert, "Expected an Insert op");

        // byte_to_char_pos converts byte offsets to char offsets for Emacs
        assert_eq!(byte_to_char_pos(old, 3), 1); // byte 3 → char 1
        assert_eq!(byte_to_char_pos(old, 4), 2); // byte 4 → char 2 (end of string)
    }

    #[test]
    fn test_cells_to_text_wide_chars_at_boundary() {
        // Simulate a 20-col line: "ABCDEFGHIJKLMNOP개인" (16 ASCII + 2 wide = 20 cols)
        use crate::backend::{Cell, CellAttrs, Color, UnderlineStyle};

        let mut cells = Vec::new();

        // 16 ASCII chars
        for ch in "ABCDEFGHIJKLMNOP".chars() {
            cells.push(Cell {
                chars: [ch, '\0', '\0', '\0', '\0', '\0'],
                char_count: 1,
                width: 1,
                fg: Color::Default,
                bg: Color::Default,
                attrs: CellAttrs::empty(),
                underline_style: UnderlineStyle::None,
                underline_color: None,
            });
        }
        // Wide char '개' (width=2)
        cells.push(Cell {
            chars: ['개', '\0', '\0', '\0', '\0', '\0'],
            char_count: 1,
            width: 2,
            fg: Color::Default,
            bg: Color::Default,
            attrs: CellAttrs::empty(),
            underline_style: UnderlineStyle::None,
            underline_color: None,
        });
        // Continuation cell (width=0)
        cells.push(Cell {
            chars: ['\0'; 6],
            char_count: 0,
            width: 0,
            fg: Color::Default,
            bg: Color::Default,
            attrs: CellAttrs::empty(),
            underline_style: UnderlineStyle::None,
            underline_color: None,
        });
        // Wide char '인' (width=2)
        cells.push(Cell {
            chars: ['인', '\0', '\0', '\0', '\0', '\0'],
            char_count: 1,
            width: 2,
            fg: Color::Default,
            bg: Color::Default,
            attrs: CellAttrs::empty(),
            underline_style: UnderlineStyle::None,
            underline_color: None,
        });
        // Continuation cell (width=0)
        cells.push(Cell {
            chars: ['\0'; 6],
            char_count: 0,
            width: 0,
            fg: Color::Default,
            bg: Color::Default,
            attrs: CellAttrs::empty(),
            underline_style: UnderlineStyle::None,
            underline_color: None,
        });

        // Without col_limit (trimmed path used by char-diff)
        let result = cells_to_text_and_spans(&cells, None);
        assert_eq!(result.text, "ABCDEFGHIJKLMNOP개인");
        assert_eq!(result.text.chars().count(), 18); // 16 ASCII + 2 wide

        // With col_limit=20 (full-width path used by overlay renderer)
        let result_full = cells_to_text_and_spans(&cells, Some(20));
        assert_eq!(result_full.text, "ABCDEFGHIJKLMNOP개인");
        assert_eq!(result_full.text.chars().count(), 18);

        // Verify trimmed hash (char-diff) produces same content
        let hash = BatchRenderer::render_cells_to_hash_static(&cells);
        assert_eq!(hash.content, "ABCDEFGHIJKLMNOP개인");
    }

    #[test]
    fn test_cells_to_text_wide_chars_with_trailing_spaces() {
        // Simulate: "AB개인" + 16 empty cols = 20-col line
        use crate::backend::{Cell, CellAttrs, Color, UnderlineStyle};

        let mut cells = Vec::new();

        for ch in "AB".chars() {
            cells.push(Cell {
                chars: [ch, '\0', '\0', '\0', '\0', '\0'],
                char_count: 1,
                width: 1,
                fg: Color::Default,
                bg: Color::Default,
                attrs: CellAttrs::empty(),
                underline_style: UnderlineStyle::None,
                underline_color: None,
            });
        }
        // '개' wide
        cells.push(Cell {
            chars: ['개', '\0', '\0', '\0', '\0', '\0'],
            char_count: 1,
            width: 2,
            fg: Color::Default,
            bg: Color::Default,
            attrs: CellAttrs::empty(),
            underline_style: UnderlineStyle::None,
            underline_color: None,
        });
        cells.push(Cell {
            chars: ['\0'; 6],
            char_count: 0,
            width: 0,
            ..cells[0].clone()
        });
        // '인' wide
        cells.push(Cell {
            chars: ['인', '\0', '\0', '\0', '\0', '\0'],
            char_count: 1,
            width: 2,
            fg: Color::Default,
            bg: Color::Default,
            attrs: CellAttrs::empty(),
            underline_style: UnderlineStyle::None,
            underline_color: None,
        });
        cells.push(Cell {
            chars: ['\0'; 6],
            char_count: 0,
            width: 0,
            ..cells[0].clone()
        });

        // 14 empty cells (cols 6-19)
        for _ in 0..14 {
            cells.push(Cell {
                chars: ['\0'; 6],
                char_count: 0,
                width: 1,
                fg: Color::Default,
                bg: Color::Default,
                attrs: CellAttrs::empty(),
                underline_style: UnderlineStyle::None,
                underline_color: None,
            });
        }

        // Full width: "AB개인" + 14 spaces
        let result_full = cells_to_text_and_spans(&cells, Some(20));
        assert_eq!(result_full.text.chars().count(), 18); // 2 + 1 + 1 + 14 spaces
        assert!(result_full.text.starts_with("AB개인"));
        assert!(result_full.text.ends_with("              ")); // 14 spaces

        // Trimmed: "AB개인"
        let hash = BatchRenderer::render_cells_to_hash_static(&cells);
        assert_eq!(hash.content, "AB개인");
        assert_eq!(hash.content.chars().count(), 4);

        // Verify byte_to_char_pos works correctly on this content
        assert_eq!(byte_to_char_pos(&hash.content, 0), 0); // 'A'
        assert_eq!(byte_to_char_pos(&hash.content, 1), 1); // 'B'
        assert_eq!(byte_to_char_pos(&hash.content, 2), 2); // '개' starts at byte 2
        assert_eq!(byte_to_char_pos(&hash.content, 5), 3); // '인' starts at byte 5
        assert_eq!(byte_to_char_pos(&hash.content, 8), 4); // end
    }

    #[test]
    fn test_char_diff_wide_to_ascii_transition() {
        // Old row: "ABCDEFGHIJKLMNOP개인" (trimmed, 18 chars)
        // New row: "hello-world" (trimmed, 11 chars)
        // Verify the text diff produces correct byte-offset ops
        let old = "ABCDEFGHIJKLMNOP개인";
        let new = "hello-world";
        let ops = BatchRenderer::compute_text_diff(old, new);

        // Apply ops to old string and verify we get new string
        let mut result = old.to_string();
        // Apply in reverse order for correct byte offsets
        let mut sorted_ops: Vec<&TextOp> = ops.iter().collect();
        sorted_ops.sort_by(|a, b| {
            let pos_a = match a {
                TextOp::Delete { start, .. } => *start,
                TextOp::Insert { offset, .. } => *offset,
            };
            let pos_b = match b {
                TextOp::Delete { start, .. } => *start,
                TextOp::Insert { offset, .. } => *offset,
            };
            pos_b.cmp(&pos_a)
        });

        for op in &sorted_ops {
            match op {
                TextOp::Delete { start, end } => {
                    result = format!("{}{}", &result[..*start], &result[*end..]);
                }
                TextOp::Insert { offset, text } => {
                    result = format!("{}{}{}", &result[..*offset], text, &result[*offset..]);
                }
            }
        }
        assert_eq!(result, new, "Applying text ops to old should produce new");
    }
}
