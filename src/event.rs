#![allow(dead_code)]

use crossbeam_channel::{bounded, Receiver, Sender};
#[cfg(unix)]
pub use std::os::unix::io::RawFd;
#[cfg(not(unix))]
pub type RawFd = i32;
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

/// Maximum queued events in EventChannel before excess events are dropped
/// (prevents unbounded memory growth / OOM when copy-mode pauses draining,
/// while preserving large legitimate bulk scrollback bursts of 10k+ lines).
const MAX_EVENT_CHANNEL_CAPACITY: usize = 65_536;

pub struct EventChannel {
    sender: Sender<TermEvent>,
    receiver: Receiver<TermEvent>,
    signal_pending: Arc<AtomicBool>,
    damage_pending: Arc<AtomicBool>,
    channel_fd: Arc<AtomicI32>,
}

impl EventChannel {
    pub fn new() -> Self {
        let (sender, receiver) = bounded(MAX_EVENT_CHANNEL_CAPACITY);
        Self {
            sender,
            receiver,
            signal_pending: Arc::new(AtomicBool::new(false)),
            damage_pending: Arc::new(AtomicBool::new(false)),
            channel_fd: Arc::new(AtomicI32::new(-1)),
        }
    }

    pub fn set_channel_fd(&self, fd: RawFd) {
        #[cfg(unix)]
        if fd >= 0 {
            set_fd_nonblocking(fd);
        }
        self.channel_fd.store(fd, Ordering::Release);
    }

    pub fn sender(&self) -> EventSender {
        EventSender {
            sender: self.sender.clone(),
            signal_pending: Arc::clone(&self.signal_pending),
            damage_pending: Arc::clone(&self.damage_pending),
            channel_fd: Arc::clone(&self.channel_fd),
        }
    }

    pub fn drain(&self) -> Vec<TermEvent> {
        self.signal_pending.store(false, Ordering::Release);
        self.damage_pending.store(false, Ordering::Release);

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

#[derive(Clone)]
pub struct EventSender {
    sender: Sender<TermEvent>,
    signal_pending: Arc<AtomicBool>,
    damage_pending: Arc<AtomicBool>,
    channel_fd: Arc<AtomicI32>,
}

impl EventSender {
    pub fn send(&self, event: TermEvent) {
        // Coalesce redundant Damage events per drain cycle: backends already
        // track exact damage bounds in get_damage(), so spamming 10+ Damage
        // events per line wastes CPU and crowds out scrollback events.
        if matches!(event, TermEvent::Damage { .. })
            && self.damage_pending.swap(true, Ordering::AcqRel)
        {
            return;
        }

        // Non-blocking try_send prevents copy-mode pauses or event floods
        // from ever blocking the producer or growing unboundedly to OOM.
        let _ = self.sender.try_send(event);

        // Coalesce async pipe notifications to at most 1 byte per drain cycle.
        // Without this + O_NONBLOCK, >16KB events in one burst fills the OS
        // pipe buffer and permanently deadlocks Emacs's main thread in write(2).
        let fd = self.channel_fd.load(Ordering::Acquire);
        if fd >= 0
            && self
                .signal_pending
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
        {
            notify_emacs(fd);
        }
    }
}

impl EventSender {
    #[cfg(test)]
    pub fn new_for_test(sender: Sender<TermEvent>) -> Self {
        Self {
            sender,
            signal_pending: Arc::new(AtomicBool::new(false)),
            damage_pending: Arc::new(AtomicBool::new(false)),
            channel_fd: Arc::new(AtomicI32::new(-1)),
        }
    }
}

#[cfg(unix)]
fn set_fd_nonblocking(fd: RawFd) {
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags >= 0 && (flags & libc::O_NONBLOCK) == 0 {
            let _ = libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
    }
}

#[cfg(unix)]
fn notify_emacs(fd: RawFd) {
    let byte: u8 = 0;
    // Non-blocking single-byte wakeup; EAGAIN/EWOULDBLOCK simply means the
    // pipe already has unread wakeup bytes queued for Emacs.
    unsafe {
        let _ = libc::write(fd, &byte as *const u8 as *const libc::c_void, 1);
    }
}

#[cfg(not(unix))]
fn notify_emacs(_fd: RawFd) {}

pub type SharedEventChannel = Arc<EventChannel>;

pub fn create_event_channel() -> SharedEventChannel {
    Arc::new(EventChannel::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_channel_caps_capacity_without_blocking() {
        let ch = EventChannel::new();
        let tx = ch.sender();
        for _ in 0..100_000 {
            tx.send(TermEvent::Bell);
        }
        let drained = ch.drain();
        assert_eq!(drained.len(), MAX_EVENT_CHANNEL_CAPACITY);
    }

    #[cfg(unix)]
    #[test]
    fn async_pipe_burst_coalesces_to_one_byte_and_never_deadlocks() {
        let mut fds = [-1i32; 2];
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        let read_fd = fds[0];
        let write_fd = fds[1];

        let ch = EventChannel::new();
        ch.set_channel_fd(write_fd);
        let tx = ch.sender();

        // 100,000 events far exceeds macOS 16KB / Linux 64KB pipe buffers;
        // must coalesce to 1 wakeup byte and never block.
        for _ in 0..100_000 {
            tx.send(TermEvent::Bell);
        }

        let mut buf = [0u8; 64];
        set_fd_nonblocking(read_fd);
        let n = unsafe { libc::read(read_fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
        assert_eq!(n, 1, "expected exactly 1 coalesced wakeup byte");

        let _ = ch.drain();
        tx.send(TermEvent::Bell);
        let n2 = unsafe { libc::read(read_fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
        assert_eq!(n2, 1, "expected fresh wakeup byte after drain");

        unsafe {
            libc::close(read_fd);
            libc::close(write_fd);
        }
    }
}
