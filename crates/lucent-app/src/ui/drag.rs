//! Drag an app icon sideways to a new slot, as in PinnedRunningApps.tsx: the drag starts after 6 px of mostly
//! horizontal motion, the dragged icon follows the pointer, its neighbours make room one slot over, and the drop
//! writes the new order to `appOrder` (`orderApps` / `moveId` in src/lib/dockApps.ts).

use lucent_core::win32::apps_enum::{AppEntry, exe_matches};

pub const START_PX: f32 = 6.0;

/// A press becomes a drag once it moved this way.
pub fn starts(dx: f32, dy: f32) -> bool {
    dx.abs() > START_PX && dx.abs() > dy.abs() * 1.2
}

/// Where the dragged icon lands: the number of other slots whose centre lies before its centre in reading order.
/// `centers`: resting centres by app index (layout order).
pub fn target(centers: &[f32], from: usize, center: f32, rtl: bool) -> usize {
    centers.iter().enumerate().filter(|&(i, &c)| i != from && if rtl { c > center } else { c < center }).count()
}

/// Offset of app `i` while `from` is dragged over `to`: the ones in between move one `step` toward `from`.
pub fn sibling_offset(i: usize, from: usize, to: usize, step: f32, rtl: bool) -> f32 {
    let shift = if rtl { -step } else { step };
    if from < to && i > from && i <= to {
        -shift
    } else if from > to && i >= to && i < from {
        shift
    } else {
        0.0
    }
}

/// The ids after moving `from` to `to` (indices in `ids`).
pub fn move_id(ids: &[String], from: usize, to: usize) -> Vec<String> {
    let mut next = ids.to_vec();
    if from < next.len() {
        let moved = next.remove(from);
        next.insert(to.min(next.len()), moved);
    }
    next
}

/// The apps in their saved order. An id changes when its app is pinned, or when its pin moves to the app's launcher
/// (`app-1.0.9\Discord.exe` -> `Discord.exe`): its program then finds the place.
pub fn order_apps(apps: Vec<AppEntry>, order: &[String], max: usize) -> Vec<AppEntry> {
    let place = |a: &AppEntry| {
        let by_exe = |exe: &String| order.iter().position(|o| exe_matches(o, exe));
        order.iter().position(|o| *o == a.id).or_else(|| a.exe_path.as_ref().filter(|_| !a.id.to_ascii_lowercase().starts_with("shell:")).and_then(by_exe))
    };
    order_by(apps, place, max)
}

/// The open apps to a side of their own, after the others, in the order they were opened. Returns how many icons come
/// before them.
pub fn split_open(apps: &mut [AppEntry]) -> usize {
    apps.sort_by_key(|a| a.opened);
    apps.iter().take_while(|a| a.opened.is_none()).count()
}

/// The open apps in `ids` were dragged into this order: they share out the places they had among the open ones.
pub fn rank_open(apps: &mut [AppEntry], ids: &[String]) {
    let mut places: Vec<u32> = apps.iter().filter(|a| ids.contains(&a.id)).filter_map(|a| a.opened).collect();
    places.sort_unstable();
    let mut places = places.into_iter();
    for id in ids {
        if let Some(app) = apps.iter_mut().find(|a| a.id == *id && a.opened.is_some()) {
            app.opened = places.next();
        }
    }
}

/// The saved order after `from` went to `to` among the icons shown side by side (`shown`). The icons of `saved` that are
/// not among them keep their places: the moved one goes right after its new neighbour (before the next one when first).
pub fn move_shown(saved: &[String], shown: &[String], from: usize, to: usize) -> Vec<String> {
    let mut next = saved.to_vec();
    let Some(moved) = shown.get(from).filter(|_| from != to) else { return next };
    let after = move_id(shown, from, to);
    next.retain(|id| id != moved);
    let find = |id: &String| next.iter().position(|v| v == id);
    let at = match to.min(after.len() - 1).checked_sub(1) {
        Some(before) => find(&after[before]).map(|i| i + 1),
        None => after.get(1).and_then(find),
    };
    next.insert(at.unwrap_or(next.len()), moved.clone());
    next
}

/// `items` sorted by their `place`, those without one after in their own order; `max` > 0 keeps the first ones.
fn order_by<T>(items: Vec<T>, place: impl Fn(&T) -> Option<usize>, max: usize) -> Vec<T> {
    let mut ranked: Vec<((bool, usize), T)> = items.into_iter().enumerate().map(|(i, t)| (place(&t).map_or((true, i), |p| (false, p)), t)).collect();
    ranked.sort_by_key(|(r, _)| *r);
    let mut out: Vec<T> = ranked.into_iter().map(|(_, t)| t).collect();
    if max > 0 {
        out.truncate(max);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_needs_a_sideways_move() {
        assert!(!starts(6.0, 0.0));
        assert!(starts(7.0, 0.0));
        assert!(!starts(7.0, 6.0), "mostly vertical");
    }

    #[test]
    fn dropping_past_two_neighbours_moves_the_icon_two_slots() {
        let centers = [21.0, 65.0, 109.0, 153.0];
        // App 0 dragged to just past app 2's centre.
        let to = target(&centers, 0, 112.0, false);
        assert_eq!(to, 2);
        assert_eq!((0..4).map(|i| sibling_offset(i, 0, to, 44.0, false)).collect::<Vec<_>>(), [0.0, -44.0, -44.0, 0.0]);
        let ids: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        assert_eq!(move_id(&ids, 0, to), ["b", "c", "a", "d"]);
        // Right to left: centres are mirrored, the count runs from the right.
        let mirrored = [153.0, 109.0, 65.0, 21.0];
        assert_eq!(target(&mirrored, 0, 62.0, true), 2);
        assert_eq!(sibling_offset(1, 0, 2, 44.0, true), 44.0);
    }

    #[test]
    fn saved_order_first_then_the_rest() {
        let order = ["c".to_string(), "a".to_string()];
        let place = |s: &&str| order.iter().position(|o| o == s);
        let got = order_by(vec!["a", "b", "c", "d"], place, 0);
        assert_eq!(got, ["c", "a", "b", "d"]);
        assert_eq!(order_by(vec!["a", "b", "c"], place, 2), ["c", "a"]);
    }

    #[test]
    fn open_apps_go_past_the_others_in_the_order_they_were_opened() {
        let app = |id: &str, opened| AppEntry { id: id.into(), name: id.into(), exe_path: None, icon_key: id.into(), pinned_path: None, launch_path: None, windows: vec![], is_active: false, opened };
        let ids = |apps: &[AppEntry]| apps.iter().map(|a| a.id.clone()).collect::<Vec<_>>();
        let mut apps = vec![app("a", None), app("b", Some(2)), app("c", None), app("d", Some(0)), app("e", Some(1))];
        assert_eq!(split_open(&mut apps), 2);
        assert_eq!(ids(&apps), ["a", "c", "d", "e", "b"]);
        // Dragged: only the open ones trade places, an app that is gone changes nothing.
        rank_open(&mut apps, &["b", "x", "d", "e"].map(String::from));
        assert_eq!(split_open(&mut apps), 2);
        assert_eq!(ids(&apps), ["a", "c", "b", "d", "e"]);
        assert_eq!(split_open(&mut []), 0);
    }

    #[test]
    fn moving_an_icon_leaves_the_ones_not_shown_beside_it_in_their_places() {
        let ids = |s: &str| s.chars().map(String::from).collect::<Vec<_>>();
        // B and D are open, so on the other side.
        let (saved, shown) = (ids("aBcDe"), ids("ace"));
        for (from, to, want) in [(0, 1, "BcaDe"), (0, 2, "BcDea"), (2, 0, "eaBcD"), (2, 1, "aeBcD"), (1, 0, "caBDe"), (1, 1, "aBcDe")] {
            assert_eq!(move_shown(&saved, &shown, from, to), ids(want), "{from} -> {to}");
        }
        // The only one shown has nowhere else to go; everything shown is a plain move.
        assert_eq!(move_shown(&saved, &ids("c"), 0, 0), saved);
        let all = ids("abcd");
        for (from, to) in (0..4).flat_map(|f| (0..4).map(move |t| (f, t))) {
            assert_eq!(move_shown(&all, &all, from, to), move_id(&all, from, to));
        }
    }

    #[test]
    fn an_app_keeps_its_place_when_its_id_changes() {
        let app = |id: &str, exe: &str| AppEntry { id: id.into(), name: id.into(), exe_path: Some(exe.into()), icon_key: id.into(), pinned_path: None, launch_path: None, windows: vec![], is_active: false, opened: None };
        let order = [r"C:\D\app-1.0.9\Discord.exe", r"c:\p\paint.exe", r"c:\b\browser.exe", "z.lnk"].map(String::from);
        // Discord's pin moved to its launcher, Paint was pinned through its shortcut; a web app is not its browser.
        let apps = vec![app(r"C:\Start\Paint.lnk", r"C:\P\Paint.exe"), app(r"shell:AppsFolder\Web", r"C:\B\browser.exe"), app("z.lnk", r"C:\z.exe"), app(r"C:\D\Discord.exe", r"C:\D\Discord.exe")];
        let got: Vec<String> = order_apps(apps, &order, 0).into_iter().map(|a| a.id).collect();
        assert_eq!(got, [r"C:\D\Discord.exe", r"C:\Start\Paint.lnk", "z.lnk", r"shell:AppsFolder\Web"]);
    }
}
