#ifndef GHOSTTY_VT_H
#define GHOSTTY_VT_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef void* ghostty_vt_terminal_t;

typedef struct ghostty_vt_bytes_s {
  const uint8_t* ptr;
  size_t len;
} ghostty_vt_bytes_t;

typedef struct ghostty_vt_cell_style_s {
  uint8_t fg_r;
  uint8_t fg_g;
  uint8_t fg_b;
  uint8_t bg_r;
  uint8_t bg_g;
  uint8_t bg_b;
  uint8_t flags;
  /* bits 0-1: fg/bg default, bits 2-3: fg/bg palette, bits 4-6: underline style */
  uint8_t color_flags;
} ghostty_vt_cell_style_t;

typedef struct ghostty_vt_cell_data_s {
  uint8_t char_bytes[4];
  uint8_t char_len;
  uint8_t width;
  uint8_t fg_r;
  uint8_t fg_g;
  uint8_t fg_b;
  uint8_t bg_r;
  uint8_t bg_g;
  uint8_t bg_b;
  uint8_t flags;
  /* bits 0-1: fg/bg default, bits 2-3: fg/bg palette, bits 4-6: underline style */
  uint8_t color_flags;
} ghostty_vt_cell_data_t;

ghostty_vt_terminal_t ghostty_vt_terminal_new(uint16_t cols, uint16_t rows);
void ghostty_vt_terminal_free(ghostty_vt_terminal_t terminal);

void ghostty_vt_terminal_set_default_colors(ghostty_vt_terminal_t terminal,
                                            uint8_t fg_r,
                                            uint8_t fg_g,
                                            uint8_t fg_b,
                                            uint8_t bg_r,
                                            uint8_t bg_g,
                                            uint8_t bg_b);

int ghostty_vt_terminal_feed(ghostty_vt_terminal_t terminal,
                             const uint8_t* bytes,
                             size_t len);

int ghostty_vt_terminal_resize(ghostty_vt_terminal_t terminal, uint16_t cols, uint16_t rows);

int ghostty_vt_terminal_scroll_viewport(ghostty_vt_terminal_t terminal, int32_t delta_lines);
int ghostty_vt_terminal_scroll_viewport_top(ghostty_vt_terminal_t terminal);
int ghostty_vt_terminal_scroll_viewport_bottom(ghostty_vt_terminal_t terminal);

bool ghostty_vt_terminal_cursor_position(ghostty_vt_terminal_t terminal,
                                         uint16_t* col_out,
                                         uint16_t* row_out);

ghostty_vt_bytes_t ghostty_vt_terminal_dump_viewport(ghostty_vt_terminal_t terminal);
ghostty_vt_bytes_t ghostty_vt_terminal_dump_viewport_row(ghostty_vt_terminal_t terminal,
                                                         uint16_t row);
ghostty_vt_bytes_t ghostty_vt_terminal_dump_viewport_row_cell_styles(ghostty_vt_terminal_t terminal,
                                                                     uint16_t row);
ghostty_vt_bytes_t ghostty_vt_terminal_dump_viewport_row_style_runs(ghostty_vt_terminal_t terminal,
                                                                    uint16_t row);
ghostty_vt_bytes_t ghostty_vt_terminal_take_dirty_viewport_rows(ghostty_vt_terminal_t terminal,
                                                                uint16_t rows);
int32_t ghostty_vt_terminal_take_viewport_scroll_delta(ghostty_vt_terminal_t terminal);
ghostty_vt_bytes_t ghostty_vt_terminal_hyperlink_at(ghostty_vt_terminal_t terminal,
                                                    uint16_t col,
                                                    uint16_t row);
ghostty_vt_bytes_t ghostty_vt_encode_key_named(const uint8_t* name,
                                               size_t name_len,
                                               uint16_t modifiers);
void ghostty_vt_bytes_free(ghostty_vt_bytes_t bytes);

ghostty_vt_cell_data_t ghostty_vt_terminal_get_cell_at(ghostty_vt_terminal_t terminal,
                                                       uint16_t row,
                                                       uint16_t col);
ghostty_vt_bytes_t ghostty_vt_terminal_dump_viewport_row_combined(ghostty_vt_terminal_t terminal,
                                                                  uint16_t row);
ghostty_vt_bytes_t ghostty_vt_terminal_dump_viewport_rows_batch(ghostty_vt_terminal_t terminal,
                                                                uint16_t start_row,
                                                                uint16_t end_row);
bool ghostty_vt_terminal_get_size(ghostty_vt_terminal_t terminal,
                                  uint16_t* cols_out,
                                  uint16_t* rows_out);
bool ghostty_vt_terminal_is_alt_screen(ghostty_vt_terminal_t terminal);

#ifdef __cplusplus
}
#endif

#endif /* GHOSTTY_VT_H */
