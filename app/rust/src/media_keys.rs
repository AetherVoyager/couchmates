//! Focused-window transport keys. No global hotkey registration or keyboard polling.
use std::cell::Cell;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    PlayPause,
    Stop,
    Next,
    Previous,
}

thread_local! {
    static ACTIVE:Cell<bool>= const { Cell::new(false) };
    static PENDING:Cell<Option<Action>>= const { Cell::new(None) };
}

pub fn active(enabled: bool) {
    PENDING.set(None);
    ACTIVE.set(enabled);
}

fn keydown(key: usize, repeat: bool) -> bool {
    if !ACTIVE.get() {
        return false;
    }
    // Win32 VK_MEDIA_* constants.
    let action = match key {
        0xb0 => Action::Next,
        0xb1 => Action::Previous,
        0xb2 => Action::Stop,
        0xb3 => Action::PlayPause,
        _ => return false,
    };
    if !repeat && PENDING.get() != Some(Action::Stop) {
        PENDING.set(Some(action));
    }
    true
}
pub fn take() -> Option<Action> {
    PENDING.take()
}

#[cfg(windows)]
pub fn hook() -> eframe::EventLoopBuilderHook {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, WM_KEYDOWN};
    use winit::platform::windows::EventLoopBuilderExtWindows;
    Box::new(|builder| {
        builder.with_msg_hook(|raw| {
            // SAFETY: winit passes a pointer to the current MSG for this callback only.
            let msg = unsafe { &*raw.cast::<MSG>() };
            msg.message == WM_KEYDOWN && keydown(msg.wParam, msg.lParam & (1 << 30) != 0)
        });
    })
}

#[test]
fn inactive_keys_pass_through_and_holds_do_not_repeat() {
    active(false);
    assert!(!keydown(0xb3, false));
    active(true);
    assert!(!keydown(65, false));
    for (key, expected) in
        [(0xb0, Action::Next), (0xb1, Action::Previous), (0xb2, Action::Stop), (0xb3, Action::PlayPause)]
    {
        assert!(keydown(key, false));
        assert_eq!(take(), Some(expected));
        assert!(keydown(key, true));
        assert_eq!(take(), None);
    }
    keydown(0xb3, false);
    active(false);
    assert_eq!(take(), None);
}
