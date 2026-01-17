#![allow(dead_code)]
//! OSC/APC/DCS Interceptor - Backend-agnostic terminal protocol handler
//!
//! Intercepts and processes terminal escape sequences before they reach the backend.
//! All protocols are handled at the module level, making them work with any backend.
//!
//! Supported protocols:
//! - OSC 52: Clipboard (set/query)
//! - OSC 7: Directory change (file:// URL)
//! - OSC 8: Hyperlinks
//! - OSC 1337: iTerm2 (images, files, notifications, badges, etc.)
//! - OSC 9: Desktop notifications (ConEmu/iTerm2)
//! - APC/OSC Kitty Graphics Protocol
//! - Kitty Keyboard Protocol
//! - Custom Audio Protocol

use crate::event::{EventSender, TermEvent};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use std::collections::HashMap;

// =============================================================================
// Data Types
// =============================================================================

#[derive(Debug, Clone, PartialEq)]
pub enum ClipboardSelection {
    Primary,
    Clipboard,
    Both,
    Custom(String),
}

impl ClipboardSelection {
    fn from_str(s: &str) -> Self {
        match s {
            "p" => Self::Primary,
            "c" => Self::Clipboard,
            "pc" | "cp" | "s" | "" => Self::Both,
            other => Self::Custom(other.to_string()),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Primary => "p",
            Self::Clipboard => "c",
            Self::Both => "pc",
            Self::Custom(s) => s,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hyperlink {
    pub id: Option<String>,
    pub uri: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InlineImage {
    pub name: Option<String>,
    pub width: Option<ImageDimension>,
    pub height: Option<ImageDimension>,
    pub preserve_aspect_ratio: bool,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImageDimension {
    Pixels(u32),
    Cells(u32),
    Percent(u32),
    Auto,
}

impl ImageDimension {
    fn parse(s: &str) -> Option<Self> {
        if s.is_empty() || s == "auto" {
            return Some(Self::Auto);
        }
        if let Some(n) = s.strip_suffix("px") {
            return n.parse().ok().map(Self::Pixels);
        }
        if let Some(n) = s.strip_suffix('%') {
            return n.parse().ok().map(Self::Percent);
        }
        s.parse().ok().map(Self::Cells)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FileTransfer {
    pub name: String,
    pub size: Option<u64>,
    pub data: Vec<u8>,
    pub inline: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DesktopNotification {
    pub title: Option<String>,
    pub body: String,
    pub urgency: NotificationUrgency,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotificationUrgency {
    Low,
    #[default]
    Normal,
    Critical,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioData {
    pub name: Option<String>,
    pub mime_type: Option<String>,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct KittyImage {
    pub action: KittyImageAction,
    pub image_id: Option<u32>,
    pub image_number: Option<u32>,
    pub placement_id: Option<u32>,
    pub format: KittyImageFormat,
    pub transmission: KittyTransmission,
    pub compression: KittyCompression,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub x_offset: Option<u32>,
    pub y_offset: Option<u32>,
    pub data: Vec<u8>,
    pub more_data: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KittyImageAction {
    #[default]
    Transmit,
    TransmitAndDisplay,
    Query,
    Display,
    Delete,
    TransmitAnimation,
    AnimationControl,
    Compose,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KittyImageFormat {
    #[default]
    Rgba,
    Rgb,
    Png,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KittyTransmission {
    #[default]
    Direct,
    File,
    TempFile,
    SharedMemory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KittyCompression {
    #[default]
    None,
    Zlib,
}

#[derive(Debug, Clone, PartialEq)]
pub struct KittyKeyboardFlags {
    pub disambiguate_escape_codes: bool,
    pub report_event_types: bool,
    pub report_alternate_keys: bool,
    pub report_all_keys_as_escape_codes: bool,
    pub report_associated_text: bool,
}

impl Default for KittyKeyboardFlags {
    fn default() -> Self {
        Self {
            disambiguate_escape_codes: false,
            report_event_types: false,
            report_alternate_keys: false,
            report_all_keys_as_escape_codes: false,
            report_associated_text: false,
        }
    }
}

impl KittyKeyboardFlags {
    fn from_bits(bits: u32) -> Self {
        Self {
            disambiguate_escape_codes: bits & 1 != 0,
            report_event_types: bits & 2 != 0,
            report_alternate_keys: bits & 4 != 0,
            report_all_keys_as_escape_codes: bits & 8 != 0,
            report_associated_text: bits & 16 != 0,
        }
    }

    pub fn to_bits(&self) -> u32 {
        let mut bits = 0u32;
        if self.disambiguate_escape_codes {
            bits |= 1;
        }
        if self.report_event_types {
            bits |= 2;
        }
        if self.report_alternate_keys {
            bits |= 4;
        }
        if self.report_all_keys_as_escape_codes {
            bits |= 8;
        }
        if self.report_associated_text {
            bits |= 16;
        }
        bits
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    Release,
    WheelUp,
    WheelDown,
    WheelLeft,
    WheelRight,
    Button4,
    Button5,
    Button6,
    Button7,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseEventType {
    Press,
    Release,
    Drag,
    Move,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MouseEvent {
    pub button: MouseButton,
    pub event_type: MouseEventType,
    pub row: u16,
    pub col: u16,
    pub shift: bool,
    pub meta: bool,
    pub ctrl: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MouseMode {
    pub basic: bool,
    pub button_event: bool,
    pub any_event: bool,
    pub sgr: bool,
    pub utf8: bool,
    pub urxvt: bool,
    pub pixel: bool,
}

impl MouseMode {
    pub fn is_enabled(&self) -> bool {
        self.basic || self.button_event || self.any_event
    }
}

// =============================================================================
// Parser State
// =============================================================================

#[derive(Debug, Clone, PartialEq)]
enum ParserState {
    Ground,
    Escape,
    EscapeIntermediate,
    CsiEntry,
    CsiParam,
    CsiIntermediate,
    OscStart,
    OscParam,
    OscPayload,
    OscEscape,
    ApcStart,
    ApcPayload,
    ApcEscape,
    DcsEntry,
    DcsParam,
    DcsPayload,
    DcsEscape,
}

// =============================================================================
// Interceptor
// =============================================================================

pub struct OscInterceptor {
    state: ParserState,
    osc_param: u32,
    osc_payload: Vec<u8>,
    csi_params: Vec<u32>,
    csi_intermediate: Vec<u8>,
    apc_payload: Vec<u8>,
    dcs_payload: Vec<u8>,
    passthrough: Vec<u8>,
    event_sender: Option<EventSender>,
    mouse_mode: MouseMode,
    kitty_keyboard_flags: KittyKeyboardFlags,
    kitty_keyboard_stack: Vec<KittyKeyboardFlags>,
    kitty_image_chunks: HashMap<u32, Vec<u8>>,
}

impl Default for OscInterceptor {
    fn default() -> Self {
        Self::new()
    }
}

impl OscInterceptor {
    pub fn new() -> Self {
        Self {
            state: ParserState::Ground,
            osc_param: 0,
            osc_payload: Vec::with_capacity(65536),
            csi_params: Vec::with_capacity(16),
            csi_intermediate: Vec::with_capacity(4),
            apc_payload: Vec::with_capacity(65536),
            dcs_payload: Vec::with_capacity(65536),
            passthrough: Vec::with_capacity(8192),
            event_sender: None,
            mouse_mode: MouseMode::default(),
            kitty_keyboard_flags: KittyKeyboardFlags::default(),
            kitty_keyboard_stack: Vec::new(),
            kitty_image_chunks: HashMap::new(),
        }
    }

    pub fn set_event_sender(&mut self, sender: EventSender) {
        self.event_sender = Some(sender);
    }

    pub fn mouse_mode(&self) -> &MouseMode {
        &self.mouse_mode
    }

    pub fn kitty_keyboard_flags(&self) -> &KittyKeyboardFlags {
        &self.kitty_keyboard_flags
    }

    pub fn process(&mut self, input: &[u8]) -> Vec<u8> {
        self.passthrough.clear();

        for &byte in input {
            self.process_byte(byte);
        }

        self.flush_incomplete();
        std::mem::take(&mut self.passthrough)
    }

    fn process_byte(&mut self, byte: u8) {
        match self.state {
            ParserState::Ground => self.handle_ground(byte),
            ParserState::Escape => self.handle_escape(byte),
            ParserState::EscapeIntermediate => self.handle_escape_intermediate(byte),
            ParserState::CsiEntry => self.handle_csi_entry(byte),
            ParserState::CsiParam => self.handle_csi_param(byte),
            ParserState::CsiIntermediate => self.handle_csi_intermediate(byte),
            ParserState::OscStart => self.handle_osc_start(byte),
            ParserState::OscParam => self.handle_osc_param(byte),
            ParserState::OscPayload => self.handle_osc_payload(byte),
            ParserState::OscEscape => self.handle_osc_escape(byte),
            ParserState::ApcStart => self.handle_apc_start(byte),
            ParserState::ApcPayload => self.handle_apc_payload(byte),
            ParserState::ApcEscape => self.handle_apc_escape(byte),
            ParserState::DcsEntry => self.handle_dcs_entry(byte),
            ParserState::DcsParam => self.handle_dcs_param(byte),
            ParserState::DcsPayload => self.handle_dcs_payload(byte),
            ParserState::DcsEscape => self.handle_dcs_escape(byte),
        }
    }

    fn handle_ground(&mut self, byte: u8) {
        if byte == 0x1B {
            self.state = ParserState::Escape;
        } else {
            self.passthrough.push(byte);
        }
    }

    fn handle_escape(&mut self, byte: u8) {
        match byte {
            b']' => {
                self.state = ParserState::OscStart;
                self.osc_param = 0;
                self.osc_payload.clear();
            }
            b'[' => {
                self.state = ParserState::CsiEntry;
                self.csi_params.clear();
                self.csi_intermediate.clear();
            }
            b'_' => {
                self.state = ParserState::ApcStart;
                self.apc_payload.clear();
            }
            b'P' => {
                self.state = ParserState::DcsEntry;
                self.dcs_payload.clear();
            }
            0x20..=0x2F => {
                self.passthrough.push(0x1B);
                self.passthrough.push(byte);
                self.state = ParserState::EscapeIntermediate;
            }
            _ => {
                self.passthrough.push(0x1B);
                self.passthrough.push(byte);
                self.state = ParserState::Ground;
            }
        }
    }

    fn handle_escape_intermediate(&mut self, byte: u8) {
        if (0x20..=0x2F).contains(&byte) {
            self.passthrough.push(byte);
        } else {
            self.passthrough.push(byte);
            self.state = ParserState::Ground;
        }
    }

    fn handle_csi_entry(&mut self, byte: u8) {
        match byte {
            b'0'..=b'9' => {
                self.csi_params.push((byte - b'0') as u32);
                self.state = ParserState::CsiParam;
            }
            b';' => {
                self.csi_params.push(0);
                self.state = ParserState::CsiParam;
            }
            b'<' | b'=' | b'>' | b'?' => {
                self.csi_intermediate.push(byte);
                self.state = ParserState::CsiParam;
            }
            0x20..=0x2F => {
                self.csi_intermediate.push(byte);
                self.state = ParserState::CsiIntermediate;
            }
            0x40..=0x7E => {
                self.handle_csi_complete(byte);
                self.state = ParserState::Ground;
            }
            _ => {
                self.pass_through_csi(byte);
                self.state = ParserState::Ground;
            }
        }
    }

    fn handle_csi_param(&mut self, byte: u8) {
        match byte {
            b'0'..=b'9' => {
                if let Some(last) = self.csi_params.last_mut() {
                    *last = last.saturating_mul(10).saturating_add((byte - b'0') as u32);
                } else {
                    self.csi_params.push((byte - b'0') as u32);
                }
            }
            b';' | b':' => {
                self.csi_params.push(0);
            }
            0x20..=0x2F => {
                self.csi_intermediate.push(byte);
                self.state = ParserState::CsiIntermediate;
            }
            0x40..=0x7E => {
                self.handle_csi_complete(byte);
                self.state = ParserState::Ground;
            }
            _ => {
                self.pass_through_csi(byte);
                self.state = ParserState::Ground;
            }
        }
    }

    fn handle_csi_intermediate(&mut self, byte: u8) {
        match byte {
            0x20..=0x2F => {
                self.csi_intermediate.push(byte);
            }
            0x40..=0x7E => {
                self.handle_csi_complete(byte);
                self.state = ParserState::Ground;
            }
            _ => {
                self.pass_through_csi(byte);
                self.state = ParserState::Ground;
            }
        }
    }

    fn handle_csi_complete(&mut self, final_byte: u8) {
        let intercepted = self.try_intercept_csi(final_byte);
        if !intercepted {
            self.pass_through_csi(final_byte);
        }
    }

    fn try_intercept_csi(&mut self, final_byte: u8) -> bool {
        let has_question = self.csi_intermediate.first() == Some(&b'?');
        let has_gt = self.csi_intermediate.first() == Some(&b'>');
        let has_lt = self.csi_intermediate.first() == Some(&b'<');

        match (final_byte, has_question, has_gt, has_lt) {
            // DEC private modes: CSI ? Ps h/l (mouse modes, etc.)
            (b'h', true, false, false) | (b'l', true, false, false) => {
                let enable = final_byte == b'h';
                let modes: Vec<u32> = self.csi_params.clone();
                for mode in modes {
                    self.handle_dec_mode(mode as u16, enable);
                }
                false
            }
            // Kitty keyboard protocol:
            // CSI ? u → Query current flags
            (b'u', true, false, false) => {
                self.handle_kitty_keyboard_query();
                true
            }
            // CSI > flags u → Push keyboard mode with flags
            (b'u', false, true, false) => {
                self.handle_kitty_keyboard_push();
                true
            }
            // CSI < count u → Pop keyboard mode (count times)
            (b'u', false, false, true) => {
                self.handle_kitty_keyboard_pop();
                true
            }
            _ => false,
        }
    }

    fn handle_dec_mode(&mut self, mode: u16, enable: bool) {
        match mode {
            1000 => self.mouse_mode.basic = enable,
            1002 => self.mouse_mode.button_event = enable,
            1003 => self.mouse_mode.any_event = enable,
            1005 => self.mouse_mode.utf8 = enable,
            1006 => self.mouse_mode.sgr = enable,
            1015 => self.mouse_mode.urxvt = enable,
            1016 => self.mouse_mode.pixel = enable,
            _ => {}
        }

        if let Some(ref sender) = self.event_sender {
            sender.send(TermEvent::MouseModeChanged {
                mode,
                enabled: enable,
            });
        }
    }

    fn handle_kitty_keyboard_query(&mut self) {
        if let Some(ref sender) = self.event_sender {
            sender.send(TermEvent::KittyKeyboardQuery);
        }
    }

    fn handle_kitty_keyboard_push(&mut self) {
        let flags = self.csi_params.first().copied().unwrap_or(0);
        let mode = self.csi_params.get(1).copied().unwrap_or(1);

        self.kitty_keyboard_stack
            .push(self.kitty_keyboard_flags.clone());

        let new_flags = KittyKeyboardFlags::from_bits(flags);
        match mode {
            1 => self.kitty_keyboard_flags = new_flags,
            2 => {
                if new_flags.disambiguate_escape_codes {
                    self.kitty_keyboard_flags.disambiguate_escape_codes = true;
                }
                if new_flags.report_event_types {
                    self.kitty_keyboard_flags.report_event_types = true;
                }
                if new_flags.report_alternate_keys {
                    self.kitty_keyboard_flags.report_alternate_keys = true;
                }
                if new_flags.report_all_keys_as_escape_codes {
                    self.kitty_keyboard_flags.report_all_keys_as_escape_codes = true;
                }
                if new_flags.report_associated_text {
                    self.kitty_keyboard_flags.report_associated_text = true;
                }
            }
            3 => {
                if !new_flags.disambiguate_escape_codes {
                    self.kitty_keyboard_flags.disambiguate_escape_codes = false;
                }
                if !new_flags.report_event_types {
                    self.kitty_keyboard_flags.report_event_types = false;
                }
                if !new_flags.report_alternate_keys {
                    self.kitty_keyboard_flags.report_alternate_keys = false;
                }
                if !new_flags.report_all_keys_as_escape_codes {
                    self.kitty_keyboard_flags.report_all_keys_as_escape_codes = false;
                }
                if !new_flags.report_associated_text {
                    self.kitty_keyboard_flags.report_associated_text = false;
                }
            }
            _ => {}
        }

        if let Some(ref sender) = self.event_sender {
            sender.send(TermEvent::KittyKeyboardPush(
                self.kitty_keyboard_flags.clone(),
            ));
        }
    }

    fn handle_kitty_keyboard_pop(&mut self) {
        let count = self.csi_params.first().copied().unwrap_or(1).max(1) as usize;
        for _ in 0..count {
            if let Some(flags) = self.kitty_keyboard_stack.pop() {
                self.kitty_keyboard_flags = flags;
            }
        }

        if let Some(ref sender) = self.event_sender {
            sender.send(TermEvent::KittyKeyboardPop(
                self.kitty_keyboard_flags.clone(),
            ));
        }
    }

    fn pass_through_csi(&mut self, final_byte: u8) {
        self.passthrough.push(0x1B);
        self.passthrough.push(b'[');
        self.passthrough.extend_from_slice(&self.csi_intermediate);
        for (i, &param) in self.csi_params.iter().enumerate() {
            if i > 0 {
                self.passthrough.push(b';');
            }
            for c in param.to_string().bytes() {
                self.passthrough.push(c);
            }
        }
        self.passthrough.push(final_byte);
    }

    fn handle_osc_start(&mut self, byte: u8) {
        if byte.is_ascii_digit() {
            self.osc_param = (byte - b'0') as u32;
            self.state = ParserState::OscParam;
        } else if byte == b';' {
            self.state = ParserState::OscPayload;
        } else if byte == 0x07 || byte == 0x9C {
            self.pass_through_osc_raw();
            self.state = ParserState::Ground;
        } else {
            self.pass_through_osc_raw();
            self.passthrough.push(byte);
            self.state = ParserState::Ground;
        }
    }

    fn handle_osc_param(&mut self, byte: u8) {
        if byte.is_ascii_digit() {
            self.osc_param = self
                .osc_param
                .saturating_mul(10)
                .saturating_add((byte - b'0') as u32);
        } else if byte == b';' {
            self.state = ParserState::OscPayload;
        } else if byte == 0x07 {
            self.handle_osc_complete();
            self.state = ParserState::Ground;
        } else if byte == 0x1B {
            self.state = ParserState::OscEscape;
        } else {
            self.pass_through_osc_raw();
            self.passthrough.push(byte);
            self.state = ParserState::Ground;
        }
    }

    fn handle_osc_payload(&mut self, byte: u8) {
        match byte {
            0x07 => {
                self.handle_osc_complete();
                self.state = ParserState::Ground;
            }
            0x1B => {
                self.state = ParserState::OscEscape;
            }
            0x9C => {
                self.handle_osc_complete();
                self.state = ParserState::Ground;
            }
            _ => {
                self.osc_payload.push(byte);
            }
        }
    }

    fn handle_osc_escape(&mut self, byte: u8) {
        if byte == b'\\' {
            self.handle_osc_complete();
            self.state = ParserState::Ground;
        } else {
            self.osc_payload.push(0x1B);
            self.osc_payload.push(byte);
            self.state = ParserState::OscPayload;
        }
    }

    fn handle_osc_complete(&mut self) {
        let intercepted = match self.osc_param {
            7 => self.handle_osc_7(),
            8 => self.handle_osc_8(),
            9 => self.handle_osc_9(),
            52 => self.handle_osc_52(),
            1337 => self.handle_osc_1337(),
            99 => self.handle_osc_99_audio(),
            _ => false,
        };

        if !intercepted {
            self.pass_through_osc_complete();
        }
    }

    fn handle_osc_7(&mut self) -> bool {
        let payload = match std::str::from_utf8(&self.osc_payload) {
            Ok(s) => s,
            Err(_) => return false,
        };

        if let Some(path) = payload.strip_prefix("file://") {
            if let Some(slash_pos) = path.find('/') {
                let dir = &path[slash_pos..];
                let decoded = url_decode(dir);
                if let Some(ref sender) = self.event_sender {
                    sender.send(TermEvent::DirectoryChanged(decoded));
                    return true;
                }
            }
        }
        false
    }

    fn handle_osc_8(&mut self) -> bool {
        let payload = match std::str::from_utf8(&self.osc_payload) {
            Ok(s) => s,
            Err(_) => return false,
        };

        let parts: Vec<&str> = payload.splitn(2, ';').collect();
        let params = parts.first().unwrap_or(&"");
        let uri = parts.get(1).unwrap_or(&"").to_string();

        let id = params
            .split(':')
            .find_map(|p| p.strip_prefix("id=").map(|s| s.to_string()));

        if let Some(ref sender) = self.event_sender {
            if uri.is_empty() {
                sender.send(TermEvent::HyperlinkEnd);
            } else {
                sender.send(TermEvent::HyperlinkStart(Hyperlink { id, uri }));
            }
            true
        } else {
            false
        }
    }

    fn handle_osc_9(&mut self) -> bool {
        let payload = match std::str::from_utf8(&self.osc_payload) {
            Ok(s) => s,
            Err(_) => return false,
        };

        if let Some(ref sender) = self.event_sender {
            sender.send(TermEvent::Notification(DesktopNotification {
                title: None,
                body: payload.to_string(),
                urgency: NotificationUrgency::Normal,
            }));
            true
        } else {
            false
        }
    }

    fn handle_osc_52(&mut self) -> bool {
        let payload = match std::str::from_utf8(&self.osc_payload) {
            Ok(s) => s,
            Err(_) => return false,
        };

        let parts: Vec<&str> = payload.splitn(2, ';').collect();
        if parts.is_empty() {
            return false;
        }

        let selection = ClipboardSelection::from_str(parts.first().unwrap_or(&""));
        let data = parts.get(1).unwrap_or(&"");

        if let Some(ref sender) = self.event_sender {
            if *data == "?" {
                sender.send(TermEvent::ClipboardQuery(selection));
            } else if data.is_empty() {
                sender.send(TermEvent::ClipboardSet {
                    selection,
                    data: String::new(),
                });
            } else {
                match BASE64.decode(data) {
                    Ok(decoded) => {
                        if let Ok(text) = String::from_utf8(decoded) {
                            sender.send(TermEvent::ClipboardSet {
                                selection,
                                data: text,
                            });
                        }
                    }
                    Err(_) => return false,
                }
            }
            true
        } else {
            false
        }
    }

    fn handle_osc_1337(&mut self) -> bool {
        let payload = match std::str::from_utf8(&self.osc_payload) {
            Ok(s) => s.to_string(),
            Err(_) => return false,
        };

        if let Some(rest) = payload.strip_prefix("File=") {
            return self.handle_iterm2_file(rest);
        }

        if let Some(rest) = payload.strip_prefix("SetBadgeFormat=") {
            return self.handle_iterm2_badge(rest);
        }

        if payload.starts_with("ClearScrollback") {
            if let Some(ref sender) = self.event_sender {
                sender.send(TermEvent::ScrollbackClear);
                return true;
            }
        }

        if let Some(rest) = payload.strip_prefix("CurrentDir=") {
            if let Some(ref sender) = self.event_sender {
                sender.send(TermEvent::DirectoryChanged(rest.to_string()));
                return true;
            }
        }

        if let Some(rest) = payload.strip_prefix("SetUserVar=") {
            return self.handle_iterm2_user_var(rest);
        }

        if let Some(rest) = payload.strip_prefix("RequestAttention=") {
            return self.handle_iterm2_attention(rest);
        }

        false
    }

    fn handle_iterm2_file(&mut self, params_and_data: &str) -> bool {
        let parts: Vec<&str> = params_and_data.splitn(2, ':').collect();
        if parts.len() != 2 {
            return false;
        }

        let params_str = parts[0];
        let base64_data = parts[1];

        let mut name: Option<String> = None;
        let mut width: Option<ImageDimension> = None;
        let mut height: Option<ImageDimension> = None;
        let mut preserve_aspect_ratio = true;
        let mut inline = true;
        let mut size: Option<u64> = None;

        for param in params_str.split(';') {
            if let Some((key, value)) = param.split_once('=') {
                match key {
                    "name" => {
                        if let Ok(decoded) = BASE64.decode(value) {
                            name = String::from_utf8(decoded).ok();
                        }
                    }
                    "width" => width = ImageDimension::parse(value),
                    "height" => height = ImageDimension::parse(value),
                    "preserveAspectRatio" => preserve_aspect_ratio = value != "0",
                    "inline" => inline = value == "1",
                    "size" => size = value.parse().ok(),
                    _ => {}
                }
            }
        }

        let data = match BASE64.decode(base64_data) {
            Ok(d) => d,
            Err(_) => return false,
        };

        if let Some(ref sender) = self.event_sender {
            if inline {
                sender.send(TermEvent::InlineImage(InlineImage {
                    name,
                    width,
                    height,
                    preserve_aspect_ratio,
                    data,
                }));
            } else {
                sender.send(TermEvent::FileTransfer(FileTransfer {
                    name: name.unwrap_or_else(|| "download".to_string()),
                    size,
                    data,
                    inline: false,
                }));
            }
            true
        } else {
            false
        }
    }

    fn handle_iterm2_badge(&mut self, base64_format: &str) -> bool {
        if let Ok(decoded) = BASE64.decode(base64_format) {
            if let Ok(format) = String::from_utf8(decoded) {
                if let Some(ref sender) = self.event_sender {
                    sender.send(TermEvent::BadgeChanged(format));
                    return true;
                }
            }
        }
        false
    }

    fn handle_iterm2_user_var(&mut self, params: &str) -> bool {
        if let Some((name, base64_value)) = params.split_once('=') {
            if let Ok(decoded) = BASE64.decode(base64_value) {
                if let Ok(value) = String::from_utf8(decoded) {
                    if let Some(ref sender) = self.event_sender {
                        sender.send(TermEvent::UserVarChanged {
                            name: name.to_string(),
                            value,
                        });
                        return true;
                    }
                }
            }
        }
        false
    }

    fn handle_iterm2_attention(&mut self, value: &str) -> bool {
        if let Some(ref sender) = self.event_sender {
            let request = match value {
                "yes" | "true" | "1" => true,
                "fireworks" => true,
                _ => false,
            };
            sender.send(TermEvent::AttentionRequest(request));
            true
        } else {
            false
        }
    }

    fn handle_osc_99_audio(&mut self) -> bool {
        let payload = match std::str::from_utf8(&self.osc_payload) {
            Ok(s) => s,
            Err(_) => return false,
        };

        let parts: Vec<&str> = payload.splitn(2, ':').collect();
        if parts.len() != 2 {
            return false;
        }

        let params_str = parts[0];
        let base64_data = parts[1];

        let mut name: Option<String> = None;
        let mut mime_type: Option<String> = None;

        for param in params_str.split(';') {
            if let Some((key, value)) = param.split_once('=') {
                match key {
                    "name" => {
                        if let Ok(decoded) = BASE64.decode(value) {
                            name = String::from_utf8(decoded).ok();
                        }
                    }
                    "type" => mime_type = Some(value.to_string()),
                    _ => {}
                }
            }
        }

        let data = match BASE64.decode(base64_data) {
            Ok(d) => d,
            Err(_) => return false,
        };

        if let Some(ref sender) = self.event_sender {
            sender.send(TermEvent::AudioData(AudioData {
                name,
                mime_type,
                data,
            }));
            true
        } else {
            false
        }
    }

    fn pass_through_osc_raw(&mut self) {
        self.passthrough.push(0x1B);
        self.passthrough.push(b']');
        if self.osc_param > 0 {
            for c in self.osc_param.to_string().bytes() {
                self.passthrough.push(c);
            }
        }
    }

    fn pass_through_osc_complete(&mut self) {
        self.passthrough.push(0x1B);
        self.passthrough.push(b']');
        for c in self.osc_param.to_string().bytes() {
            self.passthrough.push(c);
        }
        if !self.osc_payload.is_empty() {
            self.passthrough.push(b';');
            self.passthrough.extend_from_slice(&self.osc_payload);
        }
        self.passthrough.push(0x07);
    }

    fn handle_apc_start(&mut self, byte: u8) {
        if byte == 0x1B {
            self.state = ParserState::ApcEscape;
        } else if byte == 0x9C || byte == 0x07 {
            self.handle_apc_complete();
            self.state = ParserState::Ground;
        } else {
            self.apc_payload.push(byte);
            self.state = ParserState::ApcPayload;
        }
    }

    fn handle_apc_payload(&mut self, byte: u8) {
        match byte {
            0x1B => self.state = ParserState::ApcEscape,
            0x9C | 0x07 => {
                self.handle_apc_complete();
                self.state = ParserState::Ground;
            }
            _ => self.apc_payload.push(byte),
        }
    }

    fn handle_apc_escape(&mut self, byte: u8) {
        if byte == b'\\' {
            self.handle_apc_complete();
            self.state = ParserState::Ground;
        } else {
            self.apc_payload.push(0x1B);
            self.apc_payload.push(byte);
            self.state = ParserState::ApcPayload;
        }
    }

    fn handle_apc_complete(&mut self) {
        if self.apc_payload.starts_with(b"G") {
            if !self.handle_kitty_graphics_apc() {
                self.pass_through_apc();
            }
        } else {
            self.pass_through_apc();
        }
    }

    fn handle_kitty_graphics_apc(&mut self) -> bool {
        let payload = match std::str::from_utf8(&self.apc_payload[1..]) {
            Ok(s) => s,
            Err(_) => return false,
        };

        let parts: Vec<&str> = payload.splitn(2, ';').collect();
        let params_str = parts.first().unwrap_or(&"");
        let base64_data = parts.get(1).unwrap_or(&"");

        let mut image = KittyImage {
            action: KittyImageAction::default(),
            image_id: None,
            image_number: None,
            placement_id: None,
            format: KittyImageFormat::default(),
            transmission: KittyTransmission::default(),
            compression: KittyCompression::default(),
            width: None,
            height: None,
            x_offset: None,
            y_offset: None,
            data: Vec::new(),
            more_data: false,
        };

        for param in params_str.split(',') {
            if let Some((key, value)) = param.split_once('=') {
                match key {
                    "a" => {
                        image.action = match value {
                            "t" => KittyImageAction::Transmit,
                            "T" => KittyImageAction::TransmitAndDisplay,
                            "q" => KittyImageAction::Query,
                            "p" => KittyImageAction::Display,
                            "d" => KittyImageAction::Delete,
                            "f" => KittyImageAction::TransmitAnimation,
                            "a" => KittyImageAction::AnimationControl,
                            "c" => KittyImageAction::Compose,
                            _ => KittyImageAction::Transmit,
                        }
                    }
                    "i" => image.image_id = value.parse().ok(),
                    "I" => image.image_number = value.parse().ok(),
                    "p" => image.placement_id = value.parse().ok(),
                    "f" => {
                        image.format = match value {
                            "24" => KittyImageFormat::Rgb,
                            "32" => KittyImageFormat::Rgba,
                            "100" => KittyImageFormat::Png,
                            _ => KittyImageFormat::Rgba,
                        }
                    }
                    "t" => {
                        image.transmission = match value {
                            "d" => KittyTransmission::Direct,
                            "f" => KittyTransmission::File,
                            "t" => KittyTransmission::TempFile,
                            "s" => KittyTransmission::SharedMemory,
                            _ => KittyTransmission::Direct,
                        }
                    }
                    "o" => {
                        image.compression = match value {
                            "z" => KittyCompression::Zlib,
                            _ => KittyCompression::None,
                        }
                    }
                    "s" => image.width = value.parse().ok(),
                    "v" => image.height = value.parse().ok(),
                    "x" => image.x_offset = value.parse().ok(),
                    "y" => image.y_offset = value.parse().ok(),
                    "m" => image.more_data = value == "1",
                    _ => {}
                }
            }
        }

        if !base64_data.is_empty() {
            if let Ok(decoded) = BASE64.decode(base64_data) {
                image.data = decoded;
            }
        }

        if image.more_data {
            let id = image.image_id.unwrap_or(0);
            self.kitty_image_chunks
                .entry(id)
                .or_default()
                .extend_from_slice(&image.data);
            return true;
        }

        if let Some(id) = image.image_id {
            if let Some(mut chunks) = self.kitty_image_chunks.remove(&id) {
                chunks.extend_from_slice(&image.data);
                image.data = chunks;
            }
        }

        if let Some(ref sender) = self.event_sender {
            sender.send(TermEvent::KittyImage(image));
            true
        } else {
            false
        }
    }

    fn pass_through_apc(&mut self) {
        self.passthrough.push(0x1B);
        self.passthrough.push(b'_');
        self.passthrough.extend_from_slice(&self.apc_payload);
        self.passthrough.push(0x1B);
        self.passthrough.push(b'\\');
    }

    fn handle_dcs_entry(&mut self, byte: u8) {
        if byte == 0x1B {
            self.state = ParserState::DcsEscape;
        } else if byte == 0x9C {
            self.handle_dcs_complete();
            self.state = ParserState::Ground;
        } else {
            self.dcs_payload.push(byte);
            self.state = ParserState::DcsParam;
        }
    }

    fn handle_dcs_param(&mut self, byte: u8) {
        match byte {
            0x1B => self.state = ParserState::DcsEscape,
            0x9C => {
                self.handle_dcs_complete();
                self.state = ParserState::Ground;
            }
            _ => {
                self.dcs_payload.push(byte);
                self.state = ParserState::DcsPayload;
            }
        }
    }

    fn handle_dcs_payload(&mut self, byte: u8) {
        match byte {
            0x1B => self.state = ParserState::DcsEscape,
            0x9C => {
                self.handle_dcs_complete();
                self.state = ParserState::Ground;
            }
            _ => self.dcs_payload.push(byte),
        }
    }

    fn handle_dcs_escape(&mut self, byte: u8) {
        if byte == b'\\' {
            self.handle_dcs_complete();
            self.state = ParserState::Ground;
        } else {
            self.dcs_payload.push(0x1B);
            self.dcs_payload.push(byte);
            self.state = ParserState::DcsPayload;
        }
    }

    fn handle_dcs_complete(&mut self) {
        self.pass_through_dcs();
    }

    fn pass_through_dcs(&mut self) {
        self.passthrough.push(0x1B);
        self.passthrough.push(b'P');
        self.passthrough.extend_from_slice(&self.dcs_payload);
        self.passthrough.push(0x1B);
        self.passthrough.push(b'\\');
    }

    fn flush_incomplete(&mut self) {
        match self.state {
            ParserState::Ground => {}
            ParserState::Escape => {
                self.passthrough.push(0x1B);
                self.state = ParserState::Ground;
            }
            ParserState::EscapeIntermediate => {
                self.state = ParserState::Ground;
            }
            _ => {}
        }
    }

    pub fn reset(&mut self) {
        self.state = ParserState::Ground;
        self.osc_param = 0;
        self.osc_payload.clear();
        self.csi_params.clear();
        self.csi_intermediate.clear();
        self.apc_payload.clear();
        self.dcs_payload.clear();
        self.passthrough.clear();
        self.kitty_image_chunks.clear();
    }

    pub fn set_mouse_mode(&mut self, mode: u16, enable: bool) {
        self.handle_dec_mode(mode, enable);
    }

    pub fn encode_mouse_event(&self, event: &MouseEvent) -> Vec<u8> {
        if !self.mouse_mode.is_enabled() {
            return Vec::new();
        }

        let button_code = match event.button {
            MouseButton::Left => 0,
            MouseButton::Middle => 1,
            MouseButton::Right => 2,
            MouseButton::Release => 3,
            MouseButton::WheelUp => 64,
            MouseButton::WheelDown => 65,
            MouseButton::WheelLeft => 66,
            MouseButton::WheelRight => 67,
            MouseButton::Button4 => 128,
            MouseButton::Button5 => 129,
            MouseButton::Button6 => 130,
            MouseButton::Button7 => 131,
        };

        let mut modifiers = 0u8;
        if event.shift {
            modifiers |= 4;
        }
        if event.meta {
            modifiers |= 8;
        }
        if event.ctrl {
            modifiers |= 16;
        }

        let motion = match event.event_type {
            MouseEventType::Drag | MouseEventType::Move => 32,
            _ => 0,
        };

        let cb = button_code + modifiers + motion;
        let col = event.col.saturating_add(1);
        let row = event.row.saturating_add(1);

        if self.mouse_mode.sgr {
            let suffix = match event.event_type {
                MouseEventType::Release => 'm',
                _ => 'M',
            };
            format!("\x1b[<{};{};{}{}", cb, col, row, suffix).into_bytes()
        } else if self.mouse_mode.urxvt {
            format!("\x1b[{};{};{}M", cb + 32, col, row).into_bytes()
        } else {
            let mut result = vec![0x1b, b'[', b'M'];
            result.push(cb + 32);
            result.push((col.min(223) + 32) as u8);
            result.push((row.min(223) + 32) as u8);
            result
        }
    }

    pub fn encode_clipboard_response(&self, selection: &ClipboardSelection, data: &str) -> Vec<u8> {
        let encoded = BASE64.encode(data.as_bytes());
        format!("\x1b]52;{};{}\x07", selection.as_str(), encoded).into_bytes()
    }

    pub fn encode_kitty_keyboard_response(&self) -> Vec<u8> {
        format!("\x1b[?{}u", self.kitty_keyboard_flags.to_bits()).into_bytes()
    }
}

fn url_decode(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '%' {
            let hex: String = chars.by_ref().take(2).collect();
            if hex.len() == 2 {
                if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                    result.push(byte as char);
                    continue;
                }
            }
            result.push('%');
            result.push_str(&hex);
        } else {
            result.push(c);
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_interceptor_with_sender() -> (OscInterceptor, crossbeam_channel::Receiver<TermEvent>) {
        let (tx, rx) = crossbeam_channel::unbounded();
        let sender = EventSender::new_for_test(tx);
        let mut interceptor = OscInterceptor::new();
        interceptor.set_event_sender(sender);
        (interceptor, rx)
    }

    #[test]
    fn test_passthrough_normal_text() {
        let mut interceptor = OscInterceptor::new();
        let input = b"Hello, World!";
        let output = interceptor.process(input);
        assert_eq!(output, input.to_vec());
    }

    #[test]
    fn test_passthrough_csi_sequences() {
        let mut interceptor = OscInterceptor::new();
        let input = b"\x1b[10;20H";
        let output = interceptor.process(input);
        assert_eq!(output, input.to_vec());
    }

    #[test]
    fn test_passthrough_unhandled_osc() {
        let mut interceptor = OscInterceptor::new();
        let input = b"\x1b]0;My Title\x07";
        let output = interceptor.process(input);
        assert_eq!(output, input.to_vec());
    }

    #[test]
    fn test_osc_52_set_clipboard() {
        let (mut interceptor, rx) = make_interceptor_with_sender();
        let input = b"\x1b]52;c;SGVsbG8=\x07";
        let output = interceptor.process(input);

        assert!(output.is_empty());
        let event = rx.try_recv().unwrap();
        match event {
            TermEvent::ClipboardSet { selection, data } => {
                assert_eq!(selection, ClipboardSelection::Clipboard);
                assert_eq!(data, "Hello");
            }
            _ => panic!("Expected ClipboardSet event"),
        }
    }

    #[test]
    fn test_osc_52_query_clipboard() {
        let (mut interceptor, rx) = make_interceptor_with_sender();
        let input = b"\x1b]52;c;?\x07";
        let output = interceptor.process(input);

        assert!(output.is_empty());
        let event = rx.try_recv().unwrap();
        assert!(matches!(
            event,
            TermEvent::ClipboardQuery(ClipboardSelection::Clipboard)
        ));
    }

    #[test]
    fn test_osc_7_directory_change() {
        let (mut interceptor, rx) = make_interceptor_with_sender();
        let input = b"\x1b]7;file://localhost/home/user/projects\x07";
        let output = interceptor.process(input);

        assert!(output.is_empty());
        let event = rx.try_recv().unwrap();
        match event {
            TermEvent::DirectoryChanged(dir) => {
                assert_eq!(dir, "/home/user/projects");
            }
            _ => panic!("Expected DirectoryChanged event"),
        }
    }

    #[test]
    fn test_osc_8_hyperlink() {
        let (mut interceptor, rx) = make_interceptor_with_sender();
        let input = b"\x1b]8;id=link1;https://example.com\x07";
        let output = interceptor.process(input);

        assert!(output.is_empty());
        let event = rx.try_recv().unwrap();
        match event {
            TermEvent::HyperlinkStart(link) => {
                assert_eq!(link.id, Some("link1".to_string()));
                assert_eq!(link.uri, "https://example.com");
            }
            _ => panic!("Expected HyperlinkStart event"),
        }
    }

    #[test]
    fn test_osc_8_hyperlink_end() {
        let (mut interceptor, rx) = make_interceptor_with_sender();
        let input = b"\x1b]8;;\x07";
        let output = interceptor.process(input);

        assert!(output.is_empty());
        let event = rx.try_recv().unwrap();
        assert!(matches!(event, TermEvent::HyperlinkEnd));
    }

    #[test]
    fn test_osc_9_notification() {
        let (mut interceptor, rx) = make_interceptor_with_sender();
        let input = b"\x1b]9;Build complete!\x07";
        let output = interceptor.process(input);

        assert!(output.is_empty());
        let event = rx.try_recv().unwrap();
        match event {
            TermEvent::Notification(notif) => {
                assert_eq!(notif.body, "Build complete!");
            }
            _ => panic!("Expected Notification event"),
        }
    }

    #[test]
    fn test_osc_1337_inline_image() {
        let (mut interceptor, rx) = make_interceptor_with_sender();
        let name_b64 = BASE64.encode(b"test.png");
        let data_b64 = BASE64.encode(b"\x89PNG\r\n\x1a\n");
        let input = format!(
            "\x1b]1337;File=name={};inline=1;width=100px;height=50:{}\x07",
            name_b64, data_b64
        );
        let output = interceptor.process(input.as_bytes());

        assert!(output.is_empty());
        let event = rx.try_recv().unwrap();
        match event {
            TermEvent::InlineImage(img) => {
                assert_eq!(img.name, Some("test.png".to_string()));
                assert_eq!(img.width, Some(ImageDimension::Pixels(100)));
                assert_eq!(img.height, Some(ImageDimension::Cells(50)));
                assert_eq!(img.data, b"\x89PNG\r\n\x1a\n");
            }
            _ => panic!("Expected InlineImage event"),
        }
    }

    #[test]
    fn test_osc_1337_file_download() {
        let (mut interceptor, rx) = make_interceptor_with_sender();
        let name_b64 = BASE64.encode(b"document.pdf");
        let data_b64 = BASE64.encode(b"%PDF-1.4");
        let input = format!(
            "\x1b]1337;File=name={};inline=0;size=1024:{}\x07",
            name_b64, data_b64
        );
        let output = interceptor.process(input.as_bytes());

        assert!(output.is_empty());
        let event = rx.try_recv().unwrap();
        match event {
            TermEvent::FileTransfer(file) => {
                assert_eq!(file.name, "document.pdf");
                assert_eq!(file.size, Some(1024));
                assert!(!file.inline);
            }
            _ => panic!("Expected FileTransfer event"),
        }
    }

    #[test]
    fn test_osc_99_audio() {
        let (mut interceptor, rx) = make_interceptor_with_sender();
        let name_b64 = BASE64.encode(b"alert.mp3");
        let data_b64 = BASE64.encode(b"ID3\x04\x00\x00");
        let input = format!("\x1b]99;name={};type=audio/mpeg:{}\x07", name_b64, data_b64);
        let output = interceptor.process(input.as_bytes());

        assert!(output.is_empty());
        let event = rx.try_recv().unwrap();
        match event {
            TermEvent::AudioData(audio) => {
                assert_eq!(audio.name, Some("alert.mp3".to_string()));
                assert_eq!(audio.mime_type, Some("audio/mpeg".to_string()));
                assert_eq!(audio.data, b"ID3\x04\x00\x00");
            }
            _ => panic!("Expected AudioData event"),
        }
    }

    #[test]
    fn test_kitty_graphics_apc() {
        let (mut interceptor, rx) = make_interceptor_with_sender();
        let data_b64 = BASE64.encode(b"\x89PNG");
        let input = format!("\x1b_Ga=T,f=100,s=10,v=10;{}\x1b\\", data_b64);
        let output = interceptor.process(input.as_bytes());

        assert!(output.is_empty());
        let event = rx.try_recv().unwrap();
        match event {
            TermEvent::KittyImage(img) => {
                assert_eq!(img.action, KittyImageAction::TransmitAndDisplay);
                assert_eq!(img.format, KittyImageFormat::Png);
                assert_eq!(img.width, Some(10));
                assert_eq!(img.height, Some(10));
            }
            _ => panic!("Expected KittyImage event"),
        }
    }

    #[test]
    fn test_kitty_graphics_chunked() {
        let (mut interceptor, rx) = make_interceptor_with_sender();

        let chunk1 = BASE64.encode(b"CHUNK1");
        let input1 = format!("\x1b_Ga=t,i=1,m=1;{}\x1b\\", chunk1);
        interceptor.process(input1.as_bytes());
        assert!(rx.try_recv().is_err());

        let chunk2 = BASE64.encode(b"CHUNK2");
        let input2 = format!("\x1b_Ga=t,i=1,m=0;{}\x1b\\", chunk2);
        interceptor.process(input2.as_bytes());

        let event = rx.try_recv().unwrap();
        match event {
            TermEvent::KittyImage(img) => {
                assert_eq!(img.data, b"CHUNK1CHUNK2");
            }
            _ => panic!("Expected KittyImage event"),
        }
    }

    #[test]
    fn test_mouse_mode_csi() {
        let (mut interceptor, rx) = make_interceptor_with_sender();

        let input = b"\x1b[?1000;1006h";
        interceptor.process(input);

        assert!(interceptor.mouse_mode().basic);
        assert!(interceptor.mouse_mode().sgr);

        let events: Vec<_> = rx.try_iter().collect();
        assert!(events.iter().any(|e| matches!(
            e,
            TermEvent::MouseModeChanged {
                mode: 1000,
                enabled: true
            }
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            TermEvent::MouseModeChanged {
                mode: 1006,
                enabled: true
            }
        )));
    }

    #[test]
    fn test_kitty_keyboard_push_pop() {
        let (mut interceptor, rx) = make_interceptor_with_sender();

        let input = b"\x1b[>1u";
        interceptor.process(input);

        assert!(interceptor.kitty_keyboard_flags().disambiguate_escape_codes);

        let event = rx.try_recv().unwrap();
        assert!(matches!(event, TermEvent::KittyKeyboardPush(_)));

        let input2 = b"\x1b[<u";
        interceptor.process(input2);

        assert!(!interceptor.kitty_keyboard_flags().disambiguate_escape_codes);

        let event2 = rx.try_recv().unwrap();
        assert!(matches!(event2, TermEvent::KittyKeyboardPop(_)));
    }

    #[test]
    fn test_encode_mouse_sgr() {
        let mut interceptor = OscInterceptor::new();
        interceptor.set_mouse_mode(1000, true);
        interceptor.set_mouse_mode(1006, true);

        let event = MouseEvent {
            button: MouseButton::Left,
            event_type: MouseEventType::Press,
            row: 10,
            col: 20,
            shift: false,
            meta: false,
            ctrl: false,
        };

        let encoded = interceptor.encode_mouse_event(&event);
        assert_eq!(encoded, b"\x1b[<0;21;11M".to_vec());
    }

    #[test]
    fn test_encode_clipboard_response() {
        let interceptor = OscInterceptor::new();
        let response =
            interceptor.encode_clipboard_response(&ClipboardSelection::Clipboard, "Hello");
        assert_eq!(response, b"\x1b]52;c;SGVsbG8=\x07".to_vec());
    }

    #[test]
    fn test_mixed_content() {
        let (mut interceptor, rx) = make_interceptor_with_sender();
        let input = b"Hello\x1b[32m\x1b]52;c;V29ybGQ=\x07World";
        let output = interceptor.process(input);

        assert_eq!(output, b"Hello\x1b[32mWorld".to_vec());

        let event = rx.try_recv().unwrap();
        match event {
            TermEvent::ClipboardSet { data, .. } => {
                assert_eq!(data, "World");
            }
            _ => panic!("Expected ClipboardSet event"),
        }
    }

    #[test]
    fn test_url_decode() {
        assert_eq!(url_decode("/path/to/file"), "/path/to/file");
        assert_eq!(url_decode("/path%20with%20spaces"), "/path with spaces");
        assert_eq!(url_decode("/path%2Fwith%2Fslashes"), "/path/with/slashes");
    }

    #[test]
    fn test_image_dimension_parse() {
        assert_eq!(
            ImageDimension::parse("100px"),
            Some(ImageDimension::Pixels(100))
        );
        assert_eq!(
            ImageDimension::parse("50%"),
            Some(ImageDimension::Percent(50))
        );
        assert_eq!(ImageDimension::parse("10"), Some(ImageDimension::Cells(10)));
        assert_eq!(ImageDimension::parse("auto"), Some(ImageDimension::Auto));
        assert_eq!(ImageDimension::parse(""), Some(ImageDimension::Auto));
    }

    #[test]
    fn test_clipboard_selection() {
        assert_eq!(
            ClipboardSelection::from_str("c"),
            ClipboardSelection::Clipboard
        );
        assert_eq!(
            ClipboardSelection::from_str("p"),
            ClipboardSelection::Primary
        );
        assert_eq!(ClipboardSelection::from_str("pc"), ClipboardSelection::Both);
        assert_eq!(ClipboardSelection::from_str(""), ClipboardSelection::Both);
        assert_eq!(
            ClipboardSelection::from_str("s0"),
            ClipboardSelection::Custom("s0".to_string())
        );
    }
}
