//! Moving a window by an empty spot of its card, the window following the mouse itself.
//!
//! Windows' own move loop (`Window::drag_window`) draws a black outline in place of the window when « Show window
//! contents while dragging » is off, and the outline follows the window's rect: the card plus its invisible margin.

use windows::Win32::Foundation::{HWND, RECT};

/// A move under way: from the press to the release.
#[derive(Clone, Copy, Debug)]
pub struct WindowDrag {
    /// The point of the card held by the mouse, CSS px from its top-left: the same one at any scale.
    pub grab: (f64, f64),
    /// Where the card was, for Escape: its top-left and its scale.
    pub from: ((i32, i32), f64),
    /// Given up (Escape): nothing moves any more, the button is still down.
    pub over: bool,
}

impl WindowDrag {
    pub fn new(cursor: (i32, i32), pos: (i32, i32), scale: f64) -> WindowDrag {
        WindowDrag { grab: ((cursor.0 - pos.0) as f64 / scale, (cursor.1 - pos.1) as f64 / scale), from: (pos, scale), over: false }
    }
}

/// Where the card held at `grab` goes for the mouse at `cursor`: its top-left and its scale. It is at `at` now, at
/// `scale`; `rect` is its window's rect, `scale_of` the scale Windows gives a window with that rect. Pure.
///
/// A window takes the scale of the screen that holds most of it, and its size changes about the mouse: between two
/// screens of different scales there are spots where each size belongs to the other screen, and the window would flip
/// between the two at every move. It stays on its screen, sliding along the edge, until its size over there fits there.
pub fn follow(cursor: (i32, i32), grab: (f64, f64), at: (i32, i32), scale: f64, rect: impl Fn((i32, i32), f64) -> RECT, scale_of: impl Fn(RECT) -> f64) -> ((i32, i32), f64) {
    let held = |s: f64| (cursor.0 - (grab.0 * s).round() as i32, cursor.1 - (grab.1 * s).round() as i32);
    let stays = |pos, s: f64| (scale_of(rect(pos, s)) - s).abs() < 1e-6;
    let want = held(scale);
    let other = scale_of(rect(want, scale));
    if (other - scale).abs() < 1e-6 {
        return (want, scale);
    }
    if stays(held(other), other) {
        return (held(other), other);
    }
    let along = [(at.0, want.1), (want.0, at.1)].into_iter().find(|&p| stays(p, scale));
    (along.unwrap_or(at), scale)
}

/// The card let go at `pos` by the mouse at `cursor`: its top comes back under the top of the screen when it is above
/// every screen, where its title and its close button could no longer be reached. `top_of`: the top of the work area of
/// the screen with a point, None between or beside the screens. Pure.
pub fn let_go(cursor: (i32, i32), pos: (i32, i32), top_of: impl Fn((i32, i32)) -> Option<i32>) -> (i32, i32) {
    match (top_of((cursor.0, pos.1)), top_of(cursor)) {
        (None, Some(top)) if pos.1 < top => (pos.0, top),
        _ => pos,
    }
}

/// Where the mouse was at the message being handled: a quick one is already farther by now.
pub fn message_cursor() -> (i32, i32) {
    let p = unsafe { windows::Win32::UI::WindowsAndMessaging::GetMessagePos() };
    // Two signed halves: a screen can be left of the main one, or above it.
    ((p & 0xFFFF) as u16 as i16 as i32, (p >> 16) as u16 as i16 as i32)
}

/// The mouse is held by `hwnd`: its moves come here even outside the window.
pub fn capture(hwnd: HWND) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, SetCapture};
    unsafe {
        if GetCapture() != hwnd {
            SetCapture(hwnd);
        }
    }
}

/// Tell winit where the mouse is in the window just moved to `corner`. It keeps quiet about a move that ends at the same
/// spot of the window as the one before, and the window moves as far as the mouse does: at a steady speed every second
/// move was lost.
pub fn retell(hwnd: HWND, corner: (i32, i32), cursor: (i32, i32)) {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_MOUSEMOVE};
    const MK_LBUTTON: usize = 1;
    let (x, y) = ((cursor.0 - corner.0) as u16 as u32, (cursor.1 - corner.1) as u16 as u32);
    let _ = unsafe { PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(MK_LBUTTON), LPARAM((y << 16 | x) as i32 as isize)) };
}

pub fn has_capture(hwnd: HWND) -> bool {
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == hwnd }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two screens side by side, the edge between them at 1920 px: their scales.
    fn screens((left, right): (f64, f64)) -> impl Fn(RECT) -> f64 {
        move |r| if (r.left + r.right) / 2 >= 1920 { right } else { left }
    }

    /// The Settings window: a 1000 × 680 card and 23 px around it.
    fn rect(pos: (i32, i32), s: f64) -> RECT {
        let px = |v: f64| (v * s).round() as i32;
        RECT { left: pos.0 - px(23.0), top: pos.1 - px(23.0), right: pos.0 + px(1023.0), bottom: pos.1 + px(703.0) }
    }

    /// The mouse goes through `path`; every place the card had.
    fn drag(from: (i32, i32), path: impl IntoIterator<Item = (i32, i32)>, start: (i32, i32), scale: f64, both: (f64, f64)) -> Vec<((i32, i32), f64)> {
        let d = WindowDrag::new(start, from, scale);
        let mut at = (from, scale);
        path.into_iter()
            .map(|c| {
                at = follow(c, d.grab, at.0, at.1, rect, screens(both));
                at
            })
            .collect()
    }

    #[test]
    fn it_follows_the_mouse_and_a_click_moves_nothing() {
        assert_eq!(drag((100, 100), [(150, 120)], (150, 120), 1.0, (1.0, 1.0)), [((100, 100), 1.0)]);
        // At a scale where the point held is not a whole number of CSS px either.
        for x in 0..40 {
            assert_eq!(drag((100, 100), [(100 + x, 107)], (100 + x, 107), 1.75, (1.75, 1.75))[0].0, (100, 100), "{x}");
        }
        assert_eq!(drag((100, 100), [(151, 120), (90, -40)], (150, 120), 1.0, (1.0, 1.0)), [((101, 100), 1.0), ((40, -60), 1.0)]);
        // Two screens of the same scale are one.
        assert_eq!(drag((800, 100), [(2150, 120)], (850, 120), 1.0, (1.0, 1.0)), [((2100, 100), 1.0)]);
    }

    #[test]
    fn it_changes_scale_once_from_one_screen_to_the_other() {
        for right in [1.25, 1.5, 2.0, 3.0] {
            for hold in [10, 200, 500, 800, 990] {
                let there: Vec<_> = (0..1900).map(|x| (800 + hold + x, 300)).collect();
                let seen = drag((800, 280), there.clone(), (800 + hold, 300), 1.0, (1.0, right));
                assert_eq!(seen.windows(2).filter(|w| w[0].1 != w[1].1).count(), 1, "to {right}, held at {hold}");
                let last = *seen.last().unwrap();
                assert_eq!(last.1, right);
                // It is held by the same spot at its new size.
                assert!((last.0.0 as f64 + hold as f64 * right - there.last().unwrap().0 as f64).abs() <= 1.0, "{last:?}");
                // And back.
                let back = drag(last.0, (0..=800 + hold + 1899).rev().map(|x| (x, 300)), (800 + hold + 1899, 300), right, (1.0, right));
                assert_eq!(back.windows(2).filter(|w| w[0].1 != w[1].1).count(), 1, "from {right}, held at {hold}");
                assert_eq!(back.last().unwrap().1, 1.0);
                // Wherever it is, Windows agrees with its scale: nothing resizes it behind our back.
                assert!(seen.iter().chain(&back).all(|&(p, s)| screens((1.0, right))(rect(p, s)) == s));
            }
        }
    }

    #[test]
    fn let_go_above_the_screen_its_top_comes_back() {
        // One 1920 × 1080 screen, its work area 40 px down.
        let one = |(x, y): (i32, i32)| ((0..1920).contains(&x) && (0..1080).contains(&y)).then_some(40);
        assert_eq!(let_go((300, 2), (100, -560), one), (100, 40));
        assert_eq!(let_go((300, 700), (100, 500), one), (100, 500));
        // Under the bar at the top, it was put there.
        assert_eq!(let_go((300, 60), (100, 10), one), (100, 10));
        // Partly on a screen above.
        let two = |(x, y): (i32, i32)| one((x, y)).or(((0..1920).contains(&x) && (-1080..0).contains(&y)).then_some(-1080));
        assert_eq!(let_go((300, 2), (100, -560), two), (100, -560));
    }

    #[test]
    fn between_two_scales_it_slides_along_the_edge() {
        // Held near its right end, more than half of it over there, but its size over there would belong here.
        let seen = drag((800, 280), [(2300, 300), (2410, 340)], (1790, 300), 1.0, (1.0, 2.0));
        assert_eq!(seen, [((1310, 280), 1.0), ((1310, 320), 1.0)]);
    }
}
