use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};
use tracing::debug;

const DEFAULT_DEBOUNCE: Duration = Duration::from_secs(3);
const MAX_DEBOUNCE_CHANNELS: usize = 128;
const MAX_NOTIFICATION_BODY_CHARS: usize = 180;
const WORKER_QUEUE_CAP: usize = 16;

/// Pure decision helper determining whether an incoming Slack message should
/// trigger a native desktop notification.
pub fn should_notify(
    is_dm: bool,
    mentions_me: bool,
    from_me: bool,
    window_focused: bool,
    muted: bool,
) -> bool {
    if muted || from_me || window_focused {
        return false;
    }
    is_dm || mentions_me
}

/// Pure helper checking whether a Slack message text mentions the current user
/// (either directly via `<@USER_ID>` or via `@here` / `@channel` broadcast tokens).
pub fn text_mentions_user(text: &str, current_user_id: &str) -> bool {
    if !current_user_id.is_empty() {
        let direct = format!("<@{current_user_id}>");
        let direct_labeled = format!("<@{current_user_id}|");
        if text.contains(&direct) || text.contains(&direct_labeled) {
            return true;
        }
    }
    text.contains("<!here>")
        || text.contains("<!channel>")
        || text.contains("<!everyone>")
        || text.contains("@here")
        || text.contains("@channel")
}

/// Safely escape and sanitize arbitrary user text for inclusion inside an
/// AppleScript double-quoted string literal.
pub fn escape_applescript_string(input: &str) -> String {
    let mut sanitized = String::with_capacity(input.len().min(MAX_NOTIFICATION_BODY_CHARS + 8));
    let mut char_count = 0usize;
    let mut prev_space = false;

    for ch in input.chars() {
        if char_count >= MAX_NOTIFICATION_BODY_CHARS {
            sanitized.push('…');
            break;
        }
        match ch {
            '\n' | '\r' | '\t' => {
                if !prev_space && !sanitized.is_empty() {
                    sanitized.push(' ');
                    char_count += 1;
                    prev_space = true;
                }
            }
            '\0'..='\x1f' | '\x7f' => {}
            '\\' => {
                sanitized.push_str("\\\\");
                char_count += 1;
                prev_space = false;
            }
            '"' => {
                sanitized.push_str("\\\"");
                char_count += 1;
                prev_space = false;
            }
            other => {
                sanitized.push(other);
                char_count += 1;
                prev_space = other == ' ';
            }
        }
    }

    sanitized.trim().to_string()
}

/// Build the `osascript` expression for a native macOS notification.
pub fn build_osascript_notification(title: &str, subtitle: &str, body: &str) -> String {
    let body_esc = escape_applescript_string(body);
    let title_esc = escape_applescript_string(title);
    let subtitle_esc = escape_applescript_string(subtitle);

    if subtitle_esc.is_empty() {
        format!("display notification \"{body_esc}\" with title \"{title_esc}\"")
    } else {
        format!(
            "display notification \"{body_esc}\" with title \"{title_esc}\" subtitle \"{subtitle_esc}\""
        )
    }
}

/// Format an unread counter into a macOS Dock badge label (`""` clears the badge).
pub fn format_dock_badge(unread_count: u32) -> String {
    match unread_count {
        0 => String::new(),
        1..=99 => unread_count.to_string(),
        _ => "99+".to_string(),
    }
}

enum NotifyJob {
    Osascript(String),
}

/// Non-blocking native macOS notification and Dock badge manager.
///
/// - Notifications are debounced per channel key and dispatched onto a single
///   idle-sleeping background thread so the GPUI render thread is never blocked.
/// - Dock badge updates are deduplicated via an atomic counter so unchanged counts
///   perform zero AppKit work and incur 0% idle CPU.
#[derive(Clone)]
pub struct DesktopNotifier {
    muted: Arc<AtomicBool>,
    min_interval: Duration,
    last_sent: Arc<Mutex<HashMap<String, Instant>>>,
    last_badge: Arc<AtomicU32>,
    tx: Arc<OnceLock<mpsc::SyncSender<NotifyJob>>>,
    dry_run: bool,
}

impl Default for DesktopNotifier {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopNotifier {
    /// Create a live notifier whose background worker thread spawns lazily on the first notification.
    pub fn new() -> Self {
        Self::with_debounce(DEFAULT_DEBOUNCE)
    }

    /// Create a live notifier with a custom per-channel debounce interval.
    pub fn with_debounce(min_interval: Duration) -> Self {
        Self {
            muted: Arc::new(AtomicBool::new(false)),
            min_interval,
            last_sent: Arc::new(Mutex::new(HashMap::new())),
            last_badge: Arc::new(AtomicU32::new(0)),
            tx: Arc::new(OnceLock::new()),
            dry_run: false,
        }
    }

    /// Create a dry-run notifier (for unit tests) that applies mute, debounce, and
    /// badge deduplication logic without invoking macOS `osascript` or AppKit.
    pub fn dry_run(min_interval: Duration) -> Self {
        Self {
            muted: Arc::new(AtomicBool::new(false)),
            min_interval,
            last_sent: Arc::new(Mutex::new(HashMap::new())),
            last_badge: Arc::new(AtomicU32::new(0)),
            tx: Arc::new(OnceLock::new()),
            dry_run: true,
        }
    }

    fn worker_tx(&self) -> &mpsc::SyncSender<NotifyJob> {
        self.tx.get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<NotifyJob>(WORKER_QUEUE_CAP);
            let _ = std::thread::Builder::new()
                .name("fast-slack-notify".into())
                .spawn(move || {
                    while let Ok(job) = rx.recv() {
                        match job {
                            NotifyJob::Osascript(script) => run_osascript(&script),
                        }
                    }
                });
            tx
        })
    }

    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
    }

    pub fn toggle_muted(&self) -> bool {
        let prev = self.muted.fetch_xor(true, Ordering::Relaxed);
        !prev
    }

    /// Last badge count recorded by [`Self::set_dock_badge`].
    pub fn current_dock_badge(&self) -> u32 {
        self.last_badge.load(Ordering::Relaxed)
    }

    /// Deliver a debounced native macOS notification, keyed by `title`.
    pub fn notify_message(&self, title: &str, subtitle: &str, body: &str) {
        let _ = self.notify_channel_message(title, title, subtitle, body);
    }

    /// Deliver a debounced native macOS notification keyed by an explicit `channel_key`.
    /// Returns `true` if the notification passed mute + debounce checks and was queued.
    pub fn notify_channel_message(
        &self,
        channel_key: &str,
        title: &str,
        subtitle: &str,
        body: &str,
    ) -> bool {
        if self.is_muted() {
            return false;
        }
        if !self.check_and_record_debounce(channel_key, Instant::now()) {
            return false;
        }

        let script = build_osascript_notification(title, subtitle, body);
        if self.dry_run {
            return true;
        }

        let _ = self.worker_tx().try_send(NotifyJob::Osascript(script));
        true
    }

    /// Update the macOS Dock tile badge count safely.
    ///
    /// Performs no work when `unread_count` matches the previously applied value.
    pub fn set_dock_badge(&self, unread_count: u32) {
        let prev = self.last_badge.swap(unread_count, Ordering::AcqRel);
        if prev == unread_count {
            return;
        }
        if self.dry_run {
            return;
        }
        let label = format_dock_badge(unread_count);
        apply_macos_dock_badge(label);
    }

    fn check_and_record_debounce(&self, key: &str, now: Instant) -> bool {
        let Ok(mut map) = self.last_sent.lock() else {
            return false;
        };
        if let Some(&prev) = map.get(key)
            && now.duration_since(prev) < self.min_interval
        {
            return false;
        }
        if map.len() >= MAX_DEBOUNCE_CHANNELS {
            let cutoff = self.min_interval.saturating_mul(4);
            map.retain(|_, ts| now.duration_since(*ts) < cutoff);
            if map.len() >= MAX_DEBOUNCE_CHANNELS {
                map.clear();
            }
        }
        map.insert(key.to_string(), now);
        true
    }
}

#[cfg(target_os = "macos")]
fn run_osascript(script: &str) {
    use std::process::{Command, Stdio};

    let status = Command::new("/usr/bin/osascript")
        .args(["-e", script])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if let Err(err) = status {
        debug!(error = %err, "osascript notification failed");
    }
}

#[cfg(not(target_os = "macos"))]
fn run_osascript(_script: &str) {}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn apply_macos_dock_badge(label: String) {
    use std::ffi::{CString, c_char, c_int, c_void};

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
    }

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        static NSApp: *mut c_void;
    }

    unsafe extern "C" {
        static _dispatch_main_q: c_void;
        fn dispatch_async_f(
            queue: *const c_void,
            context: *mut c_void,
            work: extern "C" fn(*mut c_void),
        );
        fn pthread_main_np() -> c_int;
    }

    extern "C" fn set_badge_on_main(ctx: *mut c_void) {
        if ctx.is_null() {
            return;
        }
        // SAFETY: `ctx` was allocated by `Box::into_raw(Box::new(c_label))`.
        let c_label = unsafe { Box::from_raw(ctx.cast::<CString>()) };

        unsafe {
            // Only touch Dock tile when an NSApplication instance is already active.
            if NSApp.is_null() {
                return;
            }
            type MsgSendId = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
            type MsgSendInitCstr =
                unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_char) -> *mut c_void;
            type MsgSendVoidId = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void);
            type MsgSendVoid = unsafe extern "C" fn(*mut c_void, *mut c_void);

            let msg_id: MsgSendId = std::mem::transmute(objc_msgSend as *const ());
            let msg_init_cstr: MsgSendInitCstr = std::mem::transmute(objc_msgSend as *const ());
            let msg_void_id: MsgSendVoidId = std::mem::transmute(objc_msgSend as *const ());
            let msg_void: MsgSendVoid = std::mem::transmute(objc_msgSend as *const ());

            let sel_dock_tile = sel_registerName(c"dockTile".as_ptr());
            let dock_tile = msg_id(NSApp, sel_dock_tile);
            if dock_tile.is_null() {
                return;
            }

            let ns_string_cls = objc_getClass(c"NSString".as_ptr());
            if ns_string_cls.is_null() {
                return;
            }
            let sel_alloc = sel_registerName(c"alloc".as_ptr());
            let sel_init_utf8 = sel_registerName(c"initWithUTF8String:".as_ptr());
            let sel_set_badge = sel_registerName(c"setBadgeLabel:".as_ptr());
            let sel_release = sel_registerName(c"release".as_ptr());

            let allocated = msg_id(ns_string_cls, sel_alloc);
            if allocated.is_null() {
                return;
            }
            let ns_label = msg_init_cstr(allocated, sel_init_utf8, c_label.as_ptr());
            if !ns_label.is_null() {
                msg_void_id(dock_tile, sel_set_badge, ns_label);
                msg_void(ns_label, sel_release);
            }
        }
    }

    let Ok(c_label) = CString::new(label) else {
        return;
    };
    let raw = Box::into_raw(Box::new(c_label)).cast::<c_void>();

    // SAFETY: `raw` ownership transfers to `set_badge_on_main`, which frees it via `Box::from_raw`.
    unsafe {
        if pthread_main_np() != 0 {
            set_badge_on_main(raw);
        } else {
            let main_q = (&raw const _dispatch_main_q).cast::<c_void>();
            dispatch_async_f(main_q, raw, set_badge_on_main);
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn apply_macos_dock_badge(_label: String) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_notify_filters_focus_mute_self_and_channel_type() {
        // DM while unfocused & unmuted & from peer -> notify
        assert!(should_notify(true, false, false, false, false));
        // Mention in channel while unfocused -> notify
        assert!(should_notify(false, true, false, false, false));
        // Regular channel message without mention -> suppress
        assert!(!should_notify(false, false, false, false, false));
        // Own message -> always suppress
        assert!(!should_notify(true, true, true, false, false));
        // Window focused -> suppress
        assert!(!should_notify(true, true, false, true, false));
        // Muted -> suppress
        assert!(!should_notify(true, true, false, false, true));
    }

    #[test]
    fn detects_direct_and_broadcast_mentions() {
        assert!(text_mentions_user("hey <@U123> check this", "U123"));
        assert!(text_mentions_user("ping <@U123|nash>", "U123"));
        assert!(text_mentions_user("<!here> deploy starting", "U123"));
        assert!(text_mentions_user("@channel heads up", "U123"));
        assert!(!text_mentions_user("hello <@U999>", "U123"));
        assert!(!text_mentions_user("plain message", "U123"));
    }

    #[test]
    fn escapes_applescript_quotes_backslashes_and_newlines() {
        let script = build_osascript_notification(
            "#eng \"alerts\"",
            "Nash",
            "line 1\nline \"2\" \\path",
        );
        assert_eq!(
            script,
            "display notification \"line 1 line \\\"2\\\" \\\\path\" with title \"#eng \\\"alerts\\\"\" subtitle \"Nash\""
        );

        let no_sub = build_osascript_notification("DM", "", "hello");
        assert_eq!(no_sub, "display notification \"hello\" with title \"DM\"");
    }

    #[test]
    fn notifier_debounces_per_channel_and_respects_mute_and_badge_dedup() {
        let notifier = DesktopNotifier::dry_run(Duration::from_secs(60));

        assert!(notifier.notify_channel_message("C01", "#general", "Nash", "msg 1"));
        // Immediate second message in same channel is rate-limited
        assert!(!notifier.notify_channel_message("C01", "#general", "Nash", "msg 2"));
        // Different channel is still allowed
        assert!(notifier.notify_channel_message("C02", "#random", "Alex", "hi"));

        // Muting suppresses all notifications
        notifier.set_muted(true);
        assert!(!notifier.notify_channel_message("C03", "#ops", "Bot", "alert"));
        assert!(!notifier.toggle_muted()); // toggled back to unmuted
        assert!(notifier.notify_channel_message("C03", "#ops", "Bot", "alert"));

        // Badge tracking and formatting
        assert_eq!(format_dock_badge(0), "");
        assert_eq!(format_dock_badge(7), "7");
        assert_eq!(format_dock_badge(150), "99+");
        notifier.set_dock_badge(5);
        assert_eq!(notifier.current_dock_badge(), 5);
        notifier.set_dock_badge(0);
        assert_eq!(notifier.current_dock_badge(), 0);
    }
}
