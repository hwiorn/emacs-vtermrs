//! Graphics capability types for backend-native image protocol support
//!
//! Backends that support native image parsing (Kitty Graphics, Sixel, iTerm2)
//! implement the `GraphicsCapable` trait to advertise their capabilities.
//! The interceptor uses this to conditionally pass through image sequences.

use bitflags::bitflags;

use crate::image_storage::ImageSource;

bitflags! {
    /// Image protocols a backend can handle natively
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct GraphicsProtocols: u8 {
        const KITTY  = 0b001;
        const SIXEL  = 0b010;
        const ITERM2 = 0b100;
    }
}

/// Image format for decoded image data
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodedImageFormat {
    Rgba,
    Rgb,
    Png,
}

/// Protocol-specific metadata for an image
#[derive(Debug, Clone, PartialEq)]
pub enum ImageProtocol {
    Kitty {
        image_id: Option<u32>,
        placement_id: Option<u32>,
    },
    Sixel,
    Iterm2 {
        name: Option<String>,
        preserve_aspect_ratio: bool,
    },
}

/// A decoded image ready for display, produced by either the interceptor or a native backend
#[derive(Debug, Clone)]
pub struct DecodedImage {
    /// Unique ID for this image
    pub id: u64,
    /// Image data source
    pub source: Option<ImageSource>,
    /// Pixel dimensions (if known)
    pub pixel_width: Option<u32>,
    pub pixel_height: Option<u32>,
    /// Display dimensions in terminal cells
    pub display_rows: Option<u32>,
    pub display_cols: Option<u32>,
    /// Screen row where the image should be placed (0-based)
    pub screen_row: u16,
    /// Screen column where the image starts
    pub screen_col: u16,
    /// Image format
    pub format: DecodedImageFormat,
    /// Protocol-specific metadata
    pub protocol: ImageProtocol,
}

/// Trait for backends that can natively parse image protocols.
///
/// Backends that don't support graphics simply don't implement this trait.
/// The default `BackendExt` methods return empty results for non-capable backends.
pub trait GraphicsCapable {
    /// Query what image protocols this backend supports natively.
    fn supported_protocols(&self) -> GraphicsProtocols;

    /// Extract decoded images from the backend's internal state.
    /// Called after `process_input()` to collect any images the backend parsed.
    fn drain_images(&mut self) -> Vec<DecodedImage>;

    /// Get current image placements visible on screen.
    fn get_visible_placements(&self) -> Vec<DecodedImage>;

    /// Notify backend that an image was removed from display.
    fn notify_image_removed(&mut self, _id: u64) {}
}
