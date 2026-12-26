//! The open apps past their divider (`split_open_apps`).
use super::*;

/// An app with these windows open, as the `n`th one opened; None: closed.
fn at(id: &str, open: Option<u32>) -> AppEntry {
    let windows = open.map(|n| (100 + i64::from(n), false, false));
    AppEntry { opened: open, ..app(id, windows.as_slice()) }
}

/// The same, not pinned.
fn loose(id: &str, n: u32) -> AppEntry {
    AppEntry { pinned_path: None, ..at(id, Some(n)) }
}

fn settle(d: &mut Dock) {
    for _ in 0..5 {
        d.frame(1.0, &mut Fixed, 1.0);
    }
}

fn split_dock(list: Vec<AppEntry>) -> Dock {
    let mut d = dock(Lang::En);
    assert!(d.settings.split_open_apps, "on by default");
    d.set_apps(list);
    settle(&mut d);
    d
}

fn ids(d: &Dock) -> Vec<&str> {
    d.apps.iter().map(|a| a.id.as_str()).collect()
}

/// The icons from left to right as drawn, « | » for the divider.
fn row(d: &Dock) -> String {
    let mut items: Vec<(f32, String)> = d
        .layout
        .items
        .iter()
        .filter_map(|p| {
            let name = match p.node {
                Node::App(i) => d.apps[i].id.clone(),
                Node::Divider => "|".into(),
                _ => return None,
            };
            Some((d.pos[&d.key(p.node)], name))
        })
        .collect();
    items.sort_by(|a, b| a.0.total_cmp(&b.0));
    items.into_iter().map(|(_, name)| name).collect()
}

fn drag_to(d: &mut Dock, id: &str, x: f32) -> Option<Command> {
    let from = centre(d, id);
    d.pointer_down(Button::Left, from, None);
    for k in 1..=20 {
        d.pointer_move((from.0 + (x - from.0) * k as f32 / 20.0, from.1));
        d.frame(1.0 / 60.0, &mut Fixed, 1.0);
    }
    d.pointer_up(Button::Left, (x, from.1), &mut Fixed, 1.0)
}

#[test]
fn a_pinned_app_goes_past_the_divider_while_it_is_open() {
    let mut d = split_dock(vec![at("a", None), at("b", None), at("c", None)]);
    assert_eq!(row(&d), "abc", "nothing open: no divider");
    let width = d.layout.width;
    d.set_apps(vec![at("a", None), at("b", Some(0)), at("c", None)]);
    // It slides there: same icon, from where it was.
    let from = d.pos[&Key::App("b".into())];
    assert!(d.frame(1.0 / 60.0, &mut Fixed, 1.0).moving);
    let on_its_way = d.pos[&Key::App("b".into())];
    settle(&mut d);
    let there = d.pos[&Key::App("b".into())];
    assert!(from < on_its_way && on_its_way < there);
    assert_eq!(row(&d), "ac|b");
    // The next one opened comes last, an app without a pin too, and a minimized one stays.
    d.set_apps(vec![at("a", Some(1)), at("b", Some(0)), at("c", None), loose("x", 2)]);
    settle(&mut d);
    assert_eq!(row(&d), "c|bax");
    let mut minimized = at("b", Some(0));
    minimized.windows[0].is_minimized = true;
    d.set_apps(vec![at("a", Some(1)), minimized, at("c", None), loose("x", 2)]);
    settle(&mut d);
    assert_eq!(row(&d), "c|bax");
    // Closed: back to its own place.
    d.set_apps(vec![at("a", Some(0)), at("b", None), at("c", None)]);
    settle(&mut d);
    assert_eq!(row(&d), "bc|a");
    d.set_apps(vec![at("a", None), at("b", None), at("c", None)]);
    settle(&mut d);
    assert_eq!((row(&d).as_str(), d.layout.width), ("abc", width));
    // Everything open: no divider either.
    d.set_apps(vec![at("a", Some(2)), at("b", Some(0)), at("c", Some(1))]);
    settle(&mut d);
    assert_eq!((row(&d).as_str(), d.layout.width), ("bca", width));
}

#[test]
fn the_bar_rests_once_the_icons_are_in_their_places() {
    let mut d = split_dock(vec![at("a", None), at("b", None)]);
    d.set_apps(vec![at("a", Some(0)), at("b", None)]);
    let frames = (0..240).take_while(|_| d.frame(1.0 / 60.0, &mut Fixed, 1.0).moving).count();
    assert!((2..90).contains(&frames), "{frames} frames");
    let f = d.frame(1.0 / 60.0, &mut Fixed, 1.0);
    assert!(!f.moving && f.wake.is_none(), "nothing is drawn while nothing changes");
}

#[test]
fn switched_off_every_icon_keeps_its_place() {
    let list = || vec![at("a", Some(1)), at("b", None), at("c", Some(0)), loose("x", 2)];
    let mut d = split_dock(list());
    assert_eq!(row(&d), "b|cax");
    d.apply_settings(Settings { split_open_apps: false, ..d.settings.clone() }, Lang::En);
    d.set_apps(list());
    settle(&mut d);
    assert_eq!(row(&d), "abcx");
    // As before: any icon goes anywhere, and that order is saved.
    let end = centre(&d, "x").0 + 6.0;
    assert_eq!(drag_to(&mut d, "a", end), Some(Command::SaveOrder(["b", "c", "x", "a"].map(String::from).into())));
    assert_eq!(ids(&d), ["b", "c", "x", "a"]);
}

#[test]
fn reordering_the_pins_keeps_the_places_of_the_open_ones() {
    let list = |open: bool| vec![at("a", None), at("b", open.then_some(0)), at("c", None), at("d", open.then_some(1)), at("e", None)];
    let mut d = split_dock(list(true));
    assert_eq!(row(&d), "ace|bd");
    let end = centre(&d, "c").0 + 6.0;
    let Some(Command::SaveOrder(order)) = drag_to(&mut d, "a", end) else { panic!("no order saved") };
    assert_eq!(order, ["b", "c", "a", "d", "e"]);
    settle(&mut d);
    assert_eq!(row(&d), "cae|bd");
    // Closed again, « b » and « d » are where they were pinned.
    d.set_apps(list(false));
    settle(&mut d);
    assert_eq!(row(&d), "bcade");
    // The same on another dock, which only hears of the saved order.
    let mut other = dock(Lang::En);
    other.settings.app_order = order;
    other.set_apps(list(true));
    assert_eq!(ids(&other), ["c", "a", "e", "b", "d"]);
}

#[test]
fn an_icon_dragged_across_the_divider_stays_on_its_side() {
    let list = || vec![at("a", None), at("b", None), at("c", Some(0)), loose("x", 1)];
    let mut d = split_dock(list());
    assert_eq!(row(&d), "ab|cx");
    // A pin let go over the open apps: the last place before the divider.
    let far = centre(&d, "x").0 + 60.0;
    assert_eq!(drag_to(&mut d, "a", far), Some(Command::SaveOrder(["b", "a", "c", "x"].map(String::from).into())));
    settle(&mut d);
    assert_eq!(row(&d), "ba|cx");
    // Already there: nothing to save, and it glides back.
    let far = centre(&d, "x").0;
    assert_eq!(drag_to(&mut d, "a", far), None);
    settle(&mut d);
    assert_eq!(row(&d), "ba|cx");
    // An open app let go among the pins: the first place after the divider. It is not pinned, no order is saved.
    let saved = d.settings.app_order.clone();
    let far = centre(&d, "b").0 - 40.0;
    assert_eq!(drag_to(&mut d, "x", far), Some(Command::OpenOrder(["x", "c"].map(String::from).into())));
    settle(&mut d);
    assert_eq!((row(&d).as_str(), &d.settings.app_order), ("ba|xc", &saved));
    // The app list with the new order (`apps_enum::set_open_order`) changes nothing more; the next app comes last.
    d.set_apps(vec![at("a", None), at("b", None), at("c", Some(1)), loose("x", 0), loose("y", 2)]);
    settle(&mut d);
    assert_eq!(row(&d), "ba|xcy");
}

#[test]
fn an_app_that_opens_during_a_drag_waits_for_the_drop() {
    let mut d = split_dock(vec![at("a", None), at("b", None), at("c", Some(0)), at("d", Some(1))]);
    let (from, to) = (centre(&d, "d"), centre(&d, "c").0 - 6.0);
    d.pointer_down(Button::Left, from, None);
    d.pointer_move((from.0 - 10.0, from.1));
    d.set_apps(vec![at("a", None), at("b", Some(2)), at("c", Some(0)), at("d", Some(1))]);
    assert_eq!(ids(&d), ["a", "b", "c", "d"]);
    d.pointer_move((to, from.1));
    assert_eq!(d.pointer_up(Button::Left, (to, from.1), &mut Fixed, 1.0), Some(Command::OpenOrder(["d", "c"].map(String::from).into())));
    assert_eq!(ids(&d), ["a", "d", "c", "b"], "the drop, then the app just opened");
}

#[test]
fn a_new_pin_goes_before_the_divider() {
    for position in ["bottom", "left"] {
        let mut d = dock(Lang::En);
        d.apply_settings(Settings { position: position.into(), ..d.settings.clone() }, Lang::En);
        d.set_window(if d.side() { SIDE_ACROSS } else { 1920.0 }, 960.0);
        d.set_apps(vec![at("a", None), at("b", Some(0)), at("c", None), at("d", Some(1)), loose("x", 2)]);
        settle(&mut d);
        let mid = |d: &Dock, id: &str| d.icon_rect(id).map(|r| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)).unwrap();
        // Shown: a c | b d x. Saved: a b c d x.
        for (over, after, slot, saved) in [("a", -8.0, 0, 0), ("c", -8.0, 1, 1), ("c", 8.0, 2, 3), ("b", 8.0, 2, 3), ("x", 8.0, 2, 3)] {
            let (x, y) = mid(&d, over);
            let p = if d.side() { (x, y + after) } else { (x + after, y) };
            assert_eq!(d.pin_destination(p), Some(slot), "{position}: {over} {after}");
            assert_eq!(d.saved_slot(slot), saved, "{position}: {over} {after}");
        }
        // The mark of the last place is before the divider.
        d.preview_pin(Some(2));
        d.frame(1.0, &mut Fixed, 1.0);
        let r = d.pin_marker().unwrap();
        let along = |p: (f32, f32)| if d.side() { p.1 } else { p.0 };
        let mark = along((r[0] + r[2] / 2.0, r[1] + r[3] / 2.0));
        assert!(along(mid(&d, "c")) < mark && mark < along(mid(&d, "b")) - d.size.icon / 2.0, "{position}");
        d.preview_pin(None);
        // Every pin open: after the last of them, before the apps that are not pinned.
        d.set_apps(vec![at("a", Some(1)), at("b", Some(0)), loose("x", 2)]);
        assert_eq!((d.shelf, d.saved_slot(0)), (0, 2));
    }
}

#[test]
fn a_tray_icon_dropped_on_the_bar_joins_the_pins() {
    let mut d = dock(Lang::En);
    d.set_layout(["apps", "hidden-tray"].map(|widget| Item { instance: widget.into(), widget: widget.into(), span: Span::Auto }).into());
    d.widgets.data.apply("tray", serde_json::json!([{"id":"t","name":"Chat","exe":"C:\\Chat.exe"}]));
    let mut list = vec![at("a", None), at("b", Some(0)), at("c", None)];
    let key = "tray-item:chat|t".to_string();
    d.settings.app_order = vec!["a".into(), "b".into(), "c".into(), key.clone()];
    tray_pins::sync(&mut list, &d.settings.app_order, &d.widgets.data);
    d.set_apps(list);
    // It has no window: never past the divider.
    assert_eq!(ids(&d), ["a", "c", key.as_str(), "b"]);
    assert_eq!(d.shelf, 3);
}

#[test]
fn win_and_a_digit_follow_the_icons() {
    let mut d = split_dock(vec![at("a", None), at("b", None), at("c", None)]);
    assert_eq!(d.click_nth(1), Some(Command::Launch("a.lnk".into())));
    d.set_apps(vec![at("a", Some(0)), at("b", None), at("c", None)]);
    assert_eq!(d.click_nth(1), Some(Command::Launch("b.lnk".into())));
    assert_eq!(d.click_nth(3), Some(Command::Activate(100)));
}

#[test]
fn start_keeps_its_tiles_where_they_are() {
    let mut d = split_dock(vec![at("a", None), at("b", None)]);
    let tiles = d.start_pin_values();
    d.set_apps(vec![at("a", Some(0)), at("b", None)]);
    assert_eq!(ids(&d), ["b", "a"]);
    assert_eq!(d.start_pin_values(), tiles);
}

#[test]
fn a_double_click_opens_one_app_only() {
    let mut d = split_dock(vec![at("a", None), at("b", None), at("c", None)]);
    let p = centre(&d, "a");
    assert_eq!(click(&mut d, Button::Left, p), Some(Command::Launch("a.lnk".into())));
    // « a » is open before the second click: « b » is under the pointer now.
    d.set_apps(vec![at("a", Some(0)), at("b", None), at("c", None)]);
    settle(&mut d);
    let p = centre(&d, "b");
    d.last_click = d.last_click.take().map(|(id, _, t)| (id, p, t));
    assert_eq!(click(&mut d, Button::Left, p), None);
    // A click meant for it: elsewhere, or later.
    assert_eq!(click(&mut d, Button::Left, p), Some(Command::Launch("b.lnk".into())));
    d.last_click = Some(("c".into(), p, Instant::now() - DOUBLE_CLICK * 2));
    assert_eq!(click(&mut d, Button::Left, p), Some(Command::Launch("b.lnk".into())));
}

#[test]
fn the_preview_stays_over_its_icon_when_the_apps_before_it_close() {
    let mut d = split_dock(vec![at("a", None), at("b", Some(0)), at("c", Some(1))]);
    d.pointer_move(centre(&d, "c"));
    d.frame(0.4, &mut Fixed, 1.0);
    d.frame(0.4, &mut Fixed, 1.0);
    assert_eq!(d.preview.as_ref().map(|p| p.app.as_str()), Some("c"));
    let card = |d: &Dock| d.preview.as_ref().map(|p| p.rect[0] + p.rect[2] / 2.0).unwrap();
    assert!((card(&d) - centre(&d, "c").0).abs() < 1.0);
    // « b » opened again after it: « c » slides one place to the left, and the card is there first.
    let card_y = d.preview.as_ref().map(|p| p.rect[1] + 20.0).unwrap();
    d.pointer_move((centre(&d, "c").0, card_y));
    d.set_apps(vec![at("a", None), at("b", Some(1)), at("c", Some(0))]);
    d.frame(1.0 / 60.0, &mut Fixed, 1.0);
    let at_once = card(&d);
    settle(&mut d);
    assert!((at_once - centre(&d, "c").0).abs() < 1.0, "{at_once} for {}", centre(&d, "c").0);
}

#[test]
fn the_name_shown_is_the_icon_under_the_pointer_after_they_have_moved() {
    let mut d = split_dock(vec![at("a", None), at("b", None), at("c", None)]);
    // Windows' animation effects off: no names either.
    let name = |id: &str| (!crate::motion::reduced()).then(|| id.to_string());
    let p = centre(&d, "b");
    d.pointer_move(p);
    settle(&mut d);
    assert_eq!((d.key_at(p), d.label_app.clone()), (Some(Key::App("b".into())), name("b")));
    // « a » leaves for the other side and « b » takes its place: « c » is under the pointer, which has not moved.
    d.set_apps(vec![at("a", Some(0)), at("b", None), at("c", None)]);
    settle(&mut d);
    assert_eq!((d.key_at(p), d.label_app.clone()), (Some(Key::App("c".into())), name("c")));
}

#[test]
fn the_divider_is_a_handle_of_the_group_and_no_button() {
    let mut d = split_dock(vec![at("a", None), at("b", Some(0))]);
    d.set_layout([("apps", Span::Auto), ("clock", Span::One)].map(|(w, span)| Item { instance: w.into(), widget: w.into(), span }).into());
    settle(&mut d);
    let x = |d: &Dock| d.pill()[0] + d.pill()[2] / 2.0 + d.pos[&Key::Divider];
    let y = centre(&d, "a").1;
    let p = (x(&d), y);
    assert!(d.key_at(p).is_none() && d.separator_at(p));
    assert_eq!(click(&mut d, Button::Left, p), None);
    d.pointer_down(Button::Left, p, None);
    d.pointer_move((p.0 + 200.0, y));
    d.frame(1.0 / 60.0, &mut Fixed, 1.0);
    // Everything of the group moves together.
    assert!((x(&d) - p.0 - 200.0).abs() < 0.5);
    assert_eq!(row(&d), "a|b");
    assert!(matches!(d.pointer_up(Button::Left, (p.0 + 200.0, y), &mut Fixed, 1.0), Some(Command::MoveWidget(a, b, true)) if a == "apps" && b == "clock"));
}

#[test]
fn a_side_bar_draws_the_divider_across_its_column() {
    for position in ["left", "right"] {
        let mut d = dock(Lang::En);
        d.apply_settings(Settings { position: position.into(), ..d.settings.clone() }, Lang::En);
        d.set_window(SIDE_ACROSS, 960.0);
        d.set_apps(vec![at("a", None), at("b", None), at("c", None)]);
        settle(&mut d);
        let before = d.screen_pill()[3];
        d.set_apps(vec![at("a", None), at("b", Some(0)), at("c", None)]);
        settle(&mut d);
        let f = d.frame(1.0, &mut Fixed, 1.0);
        let bar = d.screen_pill();
        assert!(bar[3] > before, "{position}: the line has room of its own");
        let mid = |id: &str| d.icon_rect(id).map(|r| r[1] + r[3] / 2.0).unwrap();
        let line: Vec<_> = f.quads.iter().filter(|q| q.rect[3] == 1.0 && q.rect[2] > 10.0 && q.rect[2] < bar[2] && q.rect[1] > mid("c") && q.rect[1] < mid("b")).collect();
        assert_eq!(line.len(), 1, "{position}");
        let half = d.size.icon / 2.0;
        assert!(line[0].rect[1] > mid("c") + half && line[0].rect[1] < mid("b") - half, "{position}: between the icons");
        assert!((line[0].rect[0] + line[0].rect[2] / 2.0 - bar[0] - bar[2] / 2.0).abs() < 1.0, "{position}: centred");
        // The icons still answer where they are drawn.
        let p = d.icon_rect("b").map(|r| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)).unwrap();
        assert_eq!(click(&mut d, Button::Left, p), Some(Command::Activate(100)), "{position}");
    }
}

#[test]
fn a_crowded_bar_scrolls_the_divider_along_and_shows_the_app_just_opened() {
    let pins = |open: Option<usize>| (0..20).map(|i| at(&format!("app{i:02}"), (open == Some(i)).then_some(0))).collect::<Vec<_>>();
    let mut d = dock(Lang::En);
    d.set_window(700.0, d.window_height());
    d.set_apps(pins(None));
    settle(&mut d);
    assert!(d.max_scroll(0) > 0.0 && d.scroll[0] == 0.0);
    // Opened in the background: the strip stays where the user left it.
    d.set_apps(pins(Some(3)));
    settle(&mut d);
    assert_eq!(d.scroll[0], 0.0);
    d.set_apps(pins(None));
    let mut list = pins(Some(3));
    list[3].is_active = true;
    d.set_apps(list.clone());
    settle(&mut d);
    let (x, w) = d.strip_window(0).unwrap();
    let c = centre(&d, "app03").0;
    assert!(c > x && c < x + w, "the app just opened is in view");
    let div = d.pill()[0] + d.pill()[2] / 2.0 + d.pos[&Key::Divider];
    assert!(centre(&d, "app19").0 < div && div < c);
    // Scrolled back: the divider goes out of view with its icons, and is no handle there.
    d.scroll[0] = 0.0;
    d.set_apps(list);
    settle(&mut d);
    assert_eq!(d.scroll[0], 0.0, "opened a while ago: no jump");
    let div = d.pill()[0] + d.pill()[2] / 2.0 + d.pos[&Key::Divider];
    assert!(div > x + w && !d.separator_at((div, centre(&d, "app00").1)));
}

#[test]
fn the_balanced_search_box_still_measures_from_the_line_after_the_apps() {
    let mut d = dock(Lang::En);
    d.settings.auto_balance_search = true;
    d.set_layout(["search", "apps", "clock", "volume", "weather"].map(|w| Item { instance: w.into(), widget: w.into(), span: Span::One }).into());
    let mut search = Vec::new();
    for split in [true, false] {
        d.settings.split_open_apps = split;
        d.set_apps(vec![at("a", None), at("b", Some(0)), at("c", None)]);
        for _ in 0..20 {
            d.frame(1.0, &mut Fixed, 1.0);
        }
        let sep = d.layout.get(Node::Separator).unwrap();
        search.push((d.search_w, sep.x + sep.w / 2.0 - d.layout.width / 2.0));
    }
    let [(with, off), (without, off2)] = search[..] else { unreachable!() };
    // The divider's own width is taken from the search box; the line after the apps stays in the middle.
    assert!(off.abs() < 1.0 && off2.abs() < 1.0, "{off} {off2}");
    assert_eq!(without - with, 15.0);
}

#[test]
fn the_most_icons_setting_keeps_showing_the_same_ones() {
    let mut d = dock(Lang::En);
    d.settings.apps_max = 3;
    d.set_apps(vec![at("a", Some(0)), at("b", None), at("c", Some(1)), at("d", None), loose("x", 2)]);
    assert_eq!(ids(&d), ["b", "a", "c"]);
}
