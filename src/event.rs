#![allow(dead_code)]

use crossbeam_channel::{unbounded, Receiver, Sender};
use std::fs::File;
use std::io::Write;
use std::os::unix::io::{FromRawFd, RawFd};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::Arc;

use crate::scrollback::ScrollbackLine;

pub use crate::image_storage::{ImageFormat, ImageLimits, ImageSource};
pub use crate::osc_interceptor::{
    AudioData, ClipboardSelection, ColorSpec, ColorTarget, Context, ContextExitStatus,
    ContextMetadata, ContextType, CursorShape, DesktopNotification, FileTransfer, Hyperlink,
    ImageDimension, InlineImage, KittyCompression, KittyImage, KittyImageAction, KittyImageFormat,
    KittyKeyboardFlags, KittyTransmission, MouseButton, MouseEvent, MouseEventType, MouseMode,
    NotificationUrgency, ProgressState, ShellIntegrationMark, SixelImage,
};

#[derive(Debug, Clone)]
pub enum TermEvent {
    Damage {
        start_row: u16,
        end_row: u16,
    },
    CursorMoved {
        row: u16,
        col: u16,
    },
    TitleChanged(String),
    DirectoryChanged(String),
    Bell,
    ScrollbackPush(ScrollbackLine),
    ScrollbackPushBatch(Vec<ScrollbackLine>),
    ScrollbackPop,
    ScrollbackClear,
    ProcessExited(i32),
    CursorVisibilityChanged(bool),
    AltScreenChanged(bool),
    ReverseVideoChanged(bool),
    ClipboardSet {
        selection: ClipboardSelection,
        data: String,
    },
    ClipboardQuery(ClipboardSelection),
    HyperlinkStart(Hyperlink),
    HyperlinkEnd,
    MouseModeChanged {
        mode: u16,
        enabled: bool,
    },
    Notification(DesktopNotification),
    InlineImage(InlineImage),
    FileTransfer(FileTransfer),
    AudioData(AudioData),
    KittyImage(KittyImage),
    KittyKeyboardQuery,
    KittyKeyboardPush(KittyKeyboardFlags),
    KittyKeyboardPop(KittyKeyboardFlags),
    BadgeChanged(String),
    UserVarChanged {
        name: String,
        value: String,
    },
    AttentionRequest(bool),
    ContextStart(Context),
    ContextEnd(Context),
    IconNameChanged(String),
    WindowTitleChanged(String),
    ColorChanged {
        target: ColorTarget,
        color: Option<ColorSpec>,
    },
    ColorQuery(ColorTarget),
    CursorShapeChanged(CursorShape),
    ShellIntegration(ShellIntegrationMark),
    Progress(ProgressState),
    WorkingDirectoryChanged(String),
    EmacsShellCommand {
        command: String,
        args: Vec<String>,
    },
    ColorStackPush(Vec<(ColorTarget, Option<ColorSpec>)>),
    ColorStackPop(Option<u32>),
    TermProp {
        name: String,
        value: String,
    },
    LocaleChanged(String),
    WindowsTerminalAction {
        action: String,
        args: Vec<String>,
    },
    FontSizeChanged(i32),
    EmojiStyleChanged(String),
    WindowSizeQuery,
    // Kitty underline styles (CSI 4:Xm)
    UnderlineStyleChanged(crate::backend::UnderlineStyle),
    // Underline color (CSI 58:2:r:g:bm or CSI 58:5:indexm)
    UnderlineColorChanged(Option<ColorSpec>),
    // CSI 22 J - Move screen content to scrollback
    MoveScreenToScrollback,
    // CSI n + T - Unscroll (restore lines from scrollback)
    Unscroll(u16),
    // Pointer shape (OSC 22 with pointer: prefix)
    PointerShapeChanged(String),
    PointerShapePush(String),
    PointerShapePop,
    // Sixel graphics
    SixelImage(SixelImage),
}

pub struct EventChannel {
    sender: Sender<TermEvent>,
    receiver: Receiver<TermEvent>,
    signal_pending: AtomicBool,
    channel_fd: AtomicI32,
}

impl EventChannel {
    pub fn new() -> Self {
        let (sender, receiver) = unbounded();
        Self {
            sender,
            receiver,
            signal_pending: AtomicBool::new(false),
            channel_fd: AtomicI32::new(-1),
        }
    }

    pub fn set_channel_fd(&self, fd: RawFd) {
        self.channel_fd.store(fd, Ordering::Release);
    }

    pub fn sender(&self) -> EventSender {
        EventSender {
            sender: self.sender.clone(),
            signal_pending: &self.signal_pending as *const AtomicBool,
            channel_fd: &self.channel_fd as *const AtomicI32,
        }
    }

    pub fn drain(&self) -> Vec<TermEvent> {
        self.signal_pending.store(false, Ordering::Release);

        let mut events = Vec::new();
        while let Ok(event) = self.receiver.try_recv() {
            events.push(event);
        }
        events
    }

    pub fn has_pending(&self) -> bool {
        !self.receiver.is_empty()
    }
}

impl Default for EventChannel {
    fn default() -> Self {
        Self::new()
    }
}

pub struct EventSender {
    sender: Sender<TermEvent>,
    signal_pending: *const AtomicBool,
    channel_fd: *const AtomicI32,
}

// SAFETY: Raw pointers `signal_pending` and `channel_fd` point into the
// `EventChannel` held behind an `Arc`. `EventChannel` outlives all
// `EventSender` clones because senders are only created via
// `EventChannel::sender()`, which borrows the `Arc`. `AtomicBool` and
// `AtomicI32` are inherently thread-safe; no aliased mutable access occurs.
unsafe impl Send for EventSender {}
unsafe impl Sync for EventSender {}

impl EventSender {
    pub fn send(&self, event: TermEvent) {
        let _ = self.sender.send(event);

        unsafe {
            let fd = (*self.channel_fd).load(Ordering::Acquire);
            if fd >= 0 {
                notify_emacs(fd);
            }
        }
    }
}

impl Clone for EventSender {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
            signal_pending: self.signal_pending,
            channel_fd: self.channel_fd,
        }
    }
}

impl EventSender {
    #[cfg(test)]
    pub fn new_for_test(sender: Sender<TermEvent>) -> Self {
        use std::sync::atomic::AtomicBool;
        static TEST_PENDING: AtomicBool = AtomicBool::new(false);
        static TEST_FD: AtomicI32 = AtomicI32::new(-1);
        Self {
            sender,
            signal_pending: &TEST_PENDING as *const AtomicBool,
            channel_fd: &TEST_FD as *const AtomicI32,
        }
    }
}

#[cfg(unix)]
fn notify_emacs(fd: RawFd) {
    let mut file = unsafe { File::from_raw_fd(fd) };
    let _ = file.write_all(&[0u8]);
    let _ = file.flush();
    std::mem::forget(file);
}

#[cfg(not(unix))]
fn notify_emacs(_fd: RawFd) {}

pub type SharedEventChannel = Arc<EventChannel>;

pub fn create_event_channel() -> SharedEventChannel {
    Arc::new(EventChannel::new())
}
