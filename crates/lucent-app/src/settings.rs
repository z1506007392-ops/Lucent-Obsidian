//! The Settings window: a Panel of its own, opened from the dock menu, the Start menu or `--open-settings`. A sidebar
//! (smart search over every setting, in the current language and English, then the pages) beside a sheet with one page:
//! its sections as tabs over one scrolled list. Light, dark or Windows' own mode (`skin`), whatever the bar's theme is.
//! Every change is saved at once and reaches every dock live (main.rs `apply_settings`).
//!
//! Text fields commit on Enter, Tab or a click elsewhere; Escape drops the edit first, a second Escape closes.
//!
//! Every row comes from one table (`table`): drawn, searched and jumped to from the same entries.

mod skin;

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use lucent_core::{appearance, graphics};
use lucent_core::i18n::{Lang, Text, bi, tr as native, ui as tr, ui_dyn, ui_fill};
use lucent_core::storage::settings::{MAX_BAR_EXTRA, MAX_BAR_HEIGHT, MAX_TRAY_FLYOUT_SCALE, MAX_TRAY_ICON_SIZE, MIN_BAR_HEIGHT, MIN_TRAY_FLYOUT_SCALE, MIN_TRAY_ICON_SIZE, Settings, WorldClock};
use lucent_render::{Gpu, Quad, Rgba};
use windows::Win32::Foundation::RECT;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;

use self::skin::{Face, Skin};
pub use self::skin::{STONE, stone_mips};
use crate::panel::{Frame, Panel, Style};
use crate::picker;
use crate::ui::paint::Align;
use crate::ui::theme::{self, with_alpha};
use crate::widgets::data::{list, num, text};
use crate::widgets::format;
use crate::widgets::caret::Caret;
use crate::widgets::ui::{KeyIn, Ui, inside};
use crate::widgets::{Act, Data, Item};

const W: f32 = 1000.0;
const H: f32 = 680.0;
const RADIUS: f32 = 22.0;
/// The sidebar, and the sheet beside it: `EDGE` from the window's other three sides.
const SIDE: f32 = 212.0;
const EDGE: f32 = 8.0;
/// From the sheet's sides to the settings on it.
const INSET: f32 = 26.0;
/// How far a setting that depends on the one above it is moved in.
const SUB: f32 = 18.0;
const FIELD_H: f32 = 32.0;
const SLIDER_W: f32 = 300.0;
/// Between two settings side by side.
const GAP: f32 = 36.0;
/// The bar's own segments (`pills_in`).
const PILL_H: f32 = 28.0;
/// `Ui::scroll` ids: the page, the search results, the list of pages.
const PANE: u64 = 10;
const RESULTS: u64 = 11;
const NAV_LIST: u64 = 12;
/// A search jump outlines its row this long.
const FLASH: Duration = Duration::from_millis(1400);
/// City search starts this long after the last key.
const DEBOUNCE: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Tab {
    Appearance,
    Dock,
    Widgets,
    Modules,
    General,
    Keys,
    /// Game mode, power saving and the graphics card.
    Performance,
    Advanced,
    About,
}

/// The sidebar: what is on the bar, then the app itself.
const NAV: [&[Tab]; 2] = [&[Tab::Appearance, Tab::Dock, Tab::Widgets, Tab::Modules], &[Tab::General, Tab::Keys, Tab::Performance, Tab::Advanced, Tab::About]];

impl Tab {
    /// A page by its id (`--open-settings appearance`). The ids of the pages before them still open the page their
    /// settings are on now: « general » was the dock and taskbar page.
    pub fn parse(id: &str) -> Option<Tab> {
        Some(match id {
            "appearance" => Tab::Appearance,
            "dock" | "general" => Tab::Dock,
            "widgets" => Tab::Widgets,
            "modules" => Tab::Modules,
            "system" => Tab::General,
            "keys" => Tab::Keys,
            "performance" | "gaming" | "jeu" => Tab::Performance,
            "advanced" => Tab::Advanced,
            "about" | "report" => Tab::About,
            _ => return None,
        })
    }

    fn icon(self) -> &'static str {
        match self {
            Tab::Appearance => "palette",
            Tab::Dock => "bar",
            Tab::Widgets => "layout-grid",
            Tab::Modules => "puzzle",
            Tab::General => "settings-2",
            Tab::Keys => "keyboard",
            Tab::Performance => "zap",
            Tab::Advanced => "sliders-horizontal",
            Tab::About => "info",
        }
    }
}

pub fn tab_label(lang: Lang, tab: Tab) -> &'static str {
    let key = match tab {
        Tab::About => return native(lang, Text::About),
        Tab::Keys => return bi(lang, "", "Shortcuts"),
        Tab::Performance => return bi(lang, "", "Performance"),
        Tab::Appearance => "settings.group.appearance",
        Tab::Dock => "settings.dock",
        Tab::Widgets => "settings.tab.widgets",
        Tab::Modules => "settings.tab.modules",
        Tab::General => "settings.group.general",
        Tab::Advanced => "settings.tab.advanced",
    };
    tr(lang, key)
}

// ---------------------------------------------------------------- the table

#[derive(Clone, Copy, Debug)]
enum Label {
    Key(&'static str),
    Native(Text),
    /// English text with its Chinese in `i18n/native.txt`.
    En(&'static str),
    /// Proper names (accounts, brands).
    Raw(&'static str),
    /// « Clock {n} ».
    Clock(usize),
    /// The per-screen bars switch (`screens_text`).
    PerScreen,
    /// Hidden icons panel size (`tray_size_text`).
    TrayIconSize,
    /// Hidden icons card scale (`tray_flyout_text`): 0 the follow-the-bar switch, 1 the size slider.
    TrayFlyout(usize),
}

impl Label {
    fn text(self, lang: Lang) -> String {
        match self {
            Label::Key(k) => tr(lang, k).to_string(),
            Label::Native(t) => native(lang, t).to_string(),
            Label::En(en) => bi(lang, "", en).to_string(),
            Label::Raw(s) => s.to_string(),
            Label::Clock(n) => ui_fill(lang, "settings.clockN", &[("n", &(n + 1).to_string())]),
            Label::PerScreen => screens_text(lang, 1).to_string(),
            Label::TrayIconSize => tray_size_text(lang, 0).to_string(),
            Label::TrayFlyout(n) => tray_flyout_text(lang, n).to_string(),
        }
    }
}

/// Hidden icons panel size: 0 label, 1 small, 2 medium, 3 large.
fn tray_size_text(lang: Lang, which: usize) -> &'static str {
    let t: [&str; 4] = match lang {
        Lang::Zh => ["隐藏图标大小", "小", "中", "大"],
        _ => ["Hidden icons size", "Small", "Medium", "Large"],
    };
    t[which]
}

/// Hidden icons card scale: 0 the switch « follows the bar », 1 the size slider, 2 the switch's hint.
fn tray_flyout_text(lang: Lang, which: usize) -> &'static str {
    let t: [&str; 3] = match lang {
        Lang::Zh => ["隐藏图标弹窗跟随任务栏大小", "隐藏图标弹窗大小", "关闭后，调整任务栏大小时弹窗保持自己的大小"],
        _ => ["Hidden icons card follows the bar size", "Hidden icons card size", "Off: the card keeps its own size when you resize the bar"],
    };
    t[which]
}

/// Per-screen bars: 1 the switch, 2 « All bars », 3 « Screen » (followed by its number).
fn screens_text(lang: Lang, which: usize) -> &'static str {
    let t: [&str; 4] = match lang {
        Lang::Zh => ["每个屏幕的栏", "每个屏幕使用不同的栏", "所有栏", "屏幕"],
        _ => ["Bars per screen", "A different bar on each screen", "All bars", "Screen"],
    };
    t[which]
}

type GetB = fn(&Settings) -> bool;
type SetB = fn(&mut Settings, bool);
type GetS = fn(&Settings) -> String;
type SetS = fn(&mut Settings, &str);
type GetF = fn(&Settings) -> f64;
type SetF = fn(&mut Settings, f64);
type Name = fn(Lang, &str) -> String;
type Fmt = fn(Lang, f64) -> String;
type InfoFn = fn(&Ctx) -> String;

#[derive(Clone, Copy)]
struct Field {
    get: GetS,
    set: SetS,
    placeholder: &'static str,
}

/// What a button does.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Cmd {
    Picker,
    Wizard,
    Restore,
    Quit,
    DataFolder,
    ExportLayout,
    ImportLayout,
    StartImage,
    UseWindowsLogo,
    ResetStartImage,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Custom {
    /// « All bars · Screen 1 · Screen 2 »: which bar these pages edit.
    Screens,
    /// The bar as it looks now, on a day and a night sky once each has its theme; a click picks the one being edited.
    Stage,
    /// Every theme, for the one being edited.
    Themes,
    /// The themes from before the stones, folded.
    OldThemes,
    GlassStyle,
    Tints,
    Font,
    Weather,
    /// Continuous pixel slider for Hidden Icons size (opens the live flyout on the dock).
    TraySize,
    SaveRecipe,
    /// The user's own recipes.
    Presets,
    Recipes,
    Modules,
    About,
}

#[derive(Clone, Copy)]
enum Ctl {
    Toggle(GetB, SetB),
    /// Segments (on more lines when they do not fit): stored values and their names.
    Seg { values: &'static [&'static str], get: GetS, set: SetS, name: Name },
    /// Colours; the empty one is « Auto ».
    Dots { values: &'static [&'static str], get: GetS, set: SetS },
    Slider { get: GetF, set: SetF, min: f64, max: f64, step: f64, fmt: Fmt },
    /// Text fields and their widths.
    Text(Field, f32),
    Pair(Field, Field, [f32; 2]),
    Actions(&'static [(Label, Cmd)]),
    Info(InfoFn, Option<(Label, Cmd)>),
    /// The keys of a shortcut.
    Keys(&'static [Label]),
    Custom(Custom),
}

#[derive(Clone, Copy)]
struct Row {
    tab: Tab,
    sec: usize,
    label: Label,
    hint: Option<&'static str>,
    ctl: Ctl,
    show: GetB,
    /// Belongs to the setting above it.
    sub: bool,
    /// The control goes under its label, over the whole width.
    full: bool,
    /// The label is for search and the screen reader: the control shows what it is by itself.
    bare: bool,
    /// Two of these share a line.
    half: bool,
}

impl Row {
    fn when(&mut self, show: GetB) -> &mut Row {
        self.show = show;
        self
    }

    fn sub(&mut self) -> &mut Row {
        self.sub = true;
        self
    }

    fn full(&mut self) -> &mut Row {
        self.full = true;
        self
    }

    fn bare(&mut self) -> &mut Row {
        (self.full, self.bare) = (true, true);
        self
    }
}

#[derive(Clone, Copy)]
struct Sec {
    tab: Tab,
    title: Label,
    desc: Option<&'static str>,
}

struct Table {
    rows: Vec<Row>,
    secs: Vec<Sec>,
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(build)
}

struct B {
    t: Table,
    tab: Tab,
}

impl B {
    fn sec(&mut self, title: Label, desc: Option<&'static str>) {
        self.t.secs.push(Sec { tab: self.tab, title, desc });
    }

    fn row(&mut self, label: Label, hint: Option<&'static str>, ctl: Ctl) -> &mut Row {
        let sec = self.t.secs.len() - 1;
        self.t.rows.push(Row { tab: self.tab, sec, label, hint, ctl, show: |_| true, sub: false, full: false, bare: false, half: false });
        self.t.rows.last_mut().expect("just pushed")
    }

    fn custom(&mut self, label: Label, k: Custom) -> &mut Row {
        self.row(label, None, Ctl::Custom(k))
    }
}

fn seg(values: &'static [&'static str], get: GetS, set: SetS, name: Name) -> Ctl {
    Ctl::Seg { values, get, set, name }
}

const DOCK_SIZE_PRESETS: &[&str] = &["xs", "compact", "medium", "large"];

fn set_dock_size_preset(settings: &mut Settings, preset: &str) {
    let extra = settings.dock_extra_height();
    settings.size = preset.into();
    settings.set_dock_extra_height(extra);
}

fn set_dock_height_from_dial(settings: &mut Settings, height: f64) {
    if let Some(preset) = DOCK_SIZE_PRESETS.iter().copied().find(|id| f64::from(theme::size(id).height) == height) {
        set_dock_size_preset(settings, preset);
    } else {
        settings.set_dock_content_height(height);
    }
}

/// Write a Hidden Icons icon size in logical pixels: snaps to `"small"`, `"medium"` (the bar's default) or `"large"`
/// when it lands on one of those presets, otherwise stores the rounded integer pixel value.
fn set_tray_icon_px(settings: &mut Settings, size: &theme::Size, px: f32) {
    let px = px.round().clamp(MIN_TRAY_ICON_SIZE as f32, MAX_TRAY_ICON_SIZE as f32);
    let default_px = crate::widgets::tray::default_icon_px(size).round();
    settings.tray_icon_size = if (px - default_px).abs() < 0.5 {
        "medium".into()
    } else if (px - crate::widgets::tray::TRAY_SMALL_PX).abs() < 0.5 {
        "small".into()
    } else if (px - crate::widgets::tray::TRAY_LARGE_PX).abs() < 0.5 {
        "large".into()
    } else {
        (px as u32).to_string()
    };
}

/// A key's text, or `fallback` when the dictionaries have no such key.
fn dk(lang: Lang, key: &str, fallback: &str) -> String {
    ui_dyn(lang, key).unwrap_or(fallback).to_string()
}

fn parse(v: &str) -> Option<f64> {
    v.trim().replace(',', ".").parse::<f64>().ok().filter(|x| x.is_finite())
}

fn show_num(v: f64) -> String {
    if v == v.trunc() { format!("{v:.0}") } else { v.to_string() }
}

fn px(lang: Lang, v: f64) -> String {
    format!("{} px", format::int(lang, v))
}

/// Any colour of the spectrum as the accent: hue in degrees -> vivid `#RRGGBB` (HSV, saturation 0.85, value 1).
fn hue_hex(h: f64) -> String {
    let c = [5.0, 3.0, 1.0].map(|n: f64| {
        let k = (n + h.rem_euclid(360.0) / 60.0) % 6.0;
        let f = 1.0 - 0.85 * (k.min(4.0 - k).min(1.0)).max(0.0);
        (f * 255.0).round() as u8
    });
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// The accent's hue in degrees (210, system blue, for a colour without one).
fn accent_hue(s: &Settings) -> f64 {
    let Some([r, g, b, _]) = theme::hex(&s.accent) else { return 210.0 };
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = (max - min) as f64;
    if d < 1e-4 {
        return 210.0;
    }
    let (r, g, b) = (r as f64, g as f64, b as f64);
    let h = if max as f64 == r { ((g - b) / d).rem_euclid(6.0) } else if max as f64 == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    (h * 60.0).round()
}

fn deg(_: Lang, v: f64) -> String {
    format!("{}°", v.round())
}

fn pct(lang: Lang, v: f64) -> String {
    format::percent(lang, v * 100.0)
}

const LANG_CODES: [&str; 2] = ["en", "zh"];

/// Each language in its own name.
fn lang_name(code: &str) -> &'static str {
    match code {
        "zh" => "简体中文",
        _ => "English",
    }
}

/// The glass ones, then the stones from light to dark.
const THEMES: [&str; 13] = ["liquid-glass", "matte-glass", "transparent", "frost", "beige", "orange", "rose", "purple", "cobalt", "cerulean", "teal", "obsidian", "black"];
const GLASSES: usize = 3;
/// The colours from before the stones, named like the new ones.
const OLD_THEMES: [&str; 9] = ["old-frost", "old-beige", "old-orange", "old-rose", "old-purple", "old-cobalt", "old-cerulean", "old-teal", "old-obsidian"];
const TINTS: [&str; 8] = ["clear", "azure", "violet", "mint", "smoke", "rose", "amber", "ocean"];
/// shortcut: a few system accent swatches instead of the WebView's free colour input; a custom colour saved by the
/// Tauri app is kept (no swatch selected) until one is picked.
const ACCENTS: [&str; 8] = ["#0A84FF", "#5E5CE6", "#BF5AF2", "#FF375F", "#FF9F0A", "#FFD60A", "#30D158", "#64D2FF"];

/// « Thème jour et nuit »: off, Windows' light / dark mode, sunrise and sunset.
const DAY_NIGHT: [&str; 3] = ["off", "windows", "sun"];

fn day_night_key(v: &str) -> &'static str {
    match v {
        "windows" => "settings.dayNightWindows",
        "sun" => "settings.dayNightSun",
        _ => "settings.dayNightOff",
    }
}

/// A theme's name; an old one is named like the new one that took its place.
fn theme_name(lang: Lang, v: &str) -> String {
    dk(lang, &format!("theme.{}.name", v.trim_start_matches("old-")), v)
}

/// Text colours of the bar; the first is the theme's own.
const BAR_TEXTS: [&str; 8] = ["", "#FFFFFF", "#111113", "#FFD60A", "#FF9F0A", "#FF6482", "#64D2FF", "#66D4A0"];

/// « Mode Legacy » on: keep the current look, then put the original Lucent one (WinGlass / Lucent 2.x defaults: Segoe UI,
/// clear liquid glass at 0.2 frost, refraction 1, bulge, medium bar, no Clear mode). Off: the kept look comes back.
pub(crate) fn set_legacy(s: &mut Settings, on: bool) {
    if on == s.legacy_mode {
        return;
    }
    if on {
        s.legacy_backup = serde_json::json!({
            "font": s.font, "theme": s.theme, "size": s.size, "frost": s.glass_frost_level, "refraction": s.glass_refraction,
            "tint": s.glass_tint, "bulge": s.glass_bulge, "clear": s.clear_mode,
        })
        .to_string();
        s.font = "Segoe UI".into();
        s.theme = "liquid-glass".into();
        s.size = "medium".into();
        s.glass_frost_level = 0.2;
        s.glass_refraction = 1.0;
        s.glass_tint = "clear".into();
        s.glass_bulge = true;
        s.clear_mode = false;
    } else if let Ok(b) = serde_json::from_str::<serde_json::Value>(&s.legacy_backup) {
        let t = |k: &str| b.get(k).and_then(|v| v.as_str()).filter(|v| !v.is_empty()).map(str::to_string);
        if let Some(v) = t("font") { s.font = v; }
        if let Some(v) = t("theme") { s.theme = v; }
        if let Some(v) = t("size") { s.size = v; }
        if let Some(v) = t("tint") { s.glass_tint = v; }
        if let Some(v) = b.get("frost").and_then(|v| v.as_f64()) { s.glass_frost_level = v.clamp(0.0, 1.0); }
        if let Some(v) = b.get("refraction").and_then(|v| v.as_f64()) { s.glass_refraction = v.clamp(0.5, 2.0); }
        if let Some(v) = b.get("bulge").and_then(|v| v.as_bool()) { s.glass_bulge = v; }
        if let Some(v) = b.get("clear").and_then(|v| v.as_bool()) { s.clear_mode = v; }
    }
    s.legacy_mode = on;
}

/// `GLASS_STYLES` (ThemeEngine.ts): theme, frost, refraction, tint.
/// `aura` (Optimized only): frosted glass, the colours behind diffused, almost no lens (a frosted nav-bar look).
const STYLE_IDS: [&str; 7] = ["calibrated", "optical", "frost", "smoked", "lagoon", "blush", "aura"];
const STYLES: [(&str, f64, f64, &str); 7] = [
    ("liquid-glass", 0.2, 1.0, "clear"),
    ("liquid-glass", 0.0, 1.4, "clear"),
    ("liquid-glass", 0.85, 0.8, "clear"),
    ("matte-glass", 0.55, 1.0, "smoke"),
    ("liquid-glass", 0.3, 1.2, "ocean"),
    ("liquid-glass", 0.35, 1.1, "rose"),
    ("liquid-glass", 0.5, 0.7, "clear"),
];

/// The style whose four values the settings match (none once fine-tuned).
pub(crate) fn style_of(s: &Settings) -> Option<&'static str> {
    let near = |a: f64, b: f64| (a - b).abs() < 0.005;
    STYLE_IDS.iter().zip(STYLES).find(|(_, (t, f, r, tint))| s.theme == *t && near(s.glass_frost_level, *f) && near(s.glass_refraction, *r) && s.glass_tint == *tint).map(|(id, _)| *id)
}

pub(crate) fn apply_style(s: &mut Settings, id: &str) {
    if let Some(i) = STYLE_IDS.iter().position(|x| *x == id) {
        let (t, f, r, tint) = STYLES[i];
        s.theme = t.into();
        s.glass_frost_level = f;
        s.glass_refraction = r;
        s.glass_tint = tint.into();
    }
}

fn clock_label<const N: usize>(s: &Settings) -> String {
    s.world_clocks.get(N).map(|c| c.label.clone()).unwrap_or_default()
}

fn clock_zone<const N: usize>(s: &Settings) -> String {
    s.world_clocks.get(N).map(|c| c.time_zone.clone()).unwrap_or_default()
}

fn clock_mut<const N: usize>(s: &mut Settings) -> &mut WorldClock {
    while s.world_clocks.len() <= N {
        s.world_clocks.push(WorldClock { label: String::new(), time_zone: String::new() });
    }
    &mut s.world_clocks[N]
}

fn set_clock_label<const N: usize>(s: &mut Settings, v: &str) {
    clock_mut::<N>(s).label = v.trim().into();
}

fn set_clock_zone<const N: usize>(s: &mut Settings, v: &str) {
    clock_mut::<N>(s).time_zone = v.trim().into();
}

/// A starter recipe (`STARTER_RECIPES` in recipes.ts): look + layout in one click.
pub struct Recipe {
    pub id: &'static str,
    theme: &'static str,
    size: &'static str,
    position: &'static str,
    tint: &'static str,
    frost: Option<f64>,
    bulge: Option<bool>,
    auto_hide: bool,
    /// Widget id and size of each tile.
    pub layout: &'static [(&'static str, &'static str)],
}

pub const RECIPES: [Recipe; 3] = [
    Recipe {
        id: "minimal-dock",
        theme: "liquid-glass",
        size: "medium",
        position: "bottom",
        tint: "clear",
        frost: Some(0.2),
        bulge: Some(true),
        auto_hide: true,
        layout: &[("apps", "auto"), ("hidden-tray", "auto"), ("clock", "1x1")],
    },
    Recipe {
        id: "power-dev",
        theme: "obsidian",
        size: "compact",
        position: "top",
        tint: "smoke",
        frost: None,
        bulge: None,
        auto_hide: false,
        layout: &[
            ("search", "2x1"),
            ("apps", "auto"),
            ("desktops", "2x1"),
            ("cpu", "1x1"),
            ("gpu", "1x1"),
            ("ram", "1x1"),
            ("clipboard", "1x1"),
            ("hidden-tray", "auto"),
            ("clock", "1x1"),
        ],
    },
    Recipe {
        id: "win11-strip",
        theme: "matte-glass",
        size: "compact",
        position: "bottom",
        tint: "clear",
        frost: Some(0.6),
        bulge: Some(false),
        auto_hide: false,
        // No « Réseau » tile: live network speed is not a taskbar's job (Settings › Modules adds it back).
        layout: &[("search", "2x1"), ("apps", "auto"), ("hidden-tray", "auto"), ("volume", "1x1"), ("battery", "1x1"), ("clock", "1x1")],
    },
];

impl Recipe {
    pub fn name(&self, lang: Lang) -> String {
        dk(lang, &format!("recipes.{}.name", self.id), self.id)
    }

    pub fn desc(&self, lang: Lang) -> String {
        dk(lang, &format!("recipes.{}.desc", self.id), "")
    }

    /// Its look (`applyRecipe`: whitelisted appearance keys only).
    pub fn apply(&self, s: &mut Settings) {
        s.theme = self.theme.into();
        s.size = self.size.into();
        s.position = self.position.into();
        s.glass_tint = self.tint.into();
        if let Some(f) = self.frost {
            s.glass_frost_level = f;
        }
        if let Some(b) = self.bulge {
            s.glass_bulge = b;
        }
        s.clear_mode = false;
        s.auto_hide_dock = self.auto_hide;
    }

    /// Its layout with fresh instance ids; a desktop (no battery) gets no power tile.
    pub fn items(&self) -> Vec<Item> {
        let stamp = chrono::Utc::now().timestamp_millis();
        let battery = lucent_core::win32::power::has_battery();
        self.layout
            .iter()
            .filter(|(w, _)| *w != "battery" || battery)
            .enumerate()
            .map(|(i, (w, span))| Item { instance: format!("{w}-{stamp:x}{i:x}"), widget: (*w).into(), span: picker::span_of(span) })
            .collect()
    }
}

fn data_dir() -> String {
    lucent_core::storage::db::data_dir().to_string_lossy().into_owned()
}

#[allow(clippy::too_many_lines)]
fn build() -> Table {
    use Label::{Clock, En, Key as K, Native, Raw};
    let mut b = B { t: Table { rows: Vec::new(), secs: Vec::new() }, tab: Tab::Appearance };
    macro_rules! toggle {
        ($($f:ident).+) => {
            Ctl::Toggle(|s| s.$($f).+, |s, v| s.$($f).+ = v)
        };
    }
    macro_rules! slider {
        ($($f:ident).+, $lo:expr, $hi:expr, $step:expr, $fmt:expr) => {
            Ctl::Slider { get: |s| s.$($f).+, set: |s, v| s.$($f).+ = v, min: $lo, max: $hi, step: $step, fmt: $fmt }
        };
    }
    macro_rules! text {
        ($ph:expr, $($f:ident).+) => {
            Field { get: |s| s.$($f).+.clone(), set: |s, v| s.$($f).+ = v.trim().into(), placeholder: $ph }
        };
    }
    // A number field, clamped; anything that is not a number leaves the setting as it was.
    macro_rules! number {
        ($ph:expr, $lo:expr, $hi:expr, $t:ty, $($f:ident).+) => {
            Field {
                get: |s| show_num(s.$($f).+ as f64),
                set: |s, v| {
                    if let Some(x) = parse(v) {
                        s.$($f).+ = x.clamp($lo as f64, $hi as f64) as $t;
                    }
                },
                placeholder: $ph,
            }
        };
    }

    // ------------------------------------------------ Appearance
    b.sec(En("Theme"), None);
    b.custom(En("Editing"), Custom::Screens);
    b.custom(En("Preview"), Custom::Stage).bare();
    // « Thème jour et nuit »: two themes, switched with Windows' mode or the sun (`appearance` keeps them in step).
    b.row(K("settings.dayNight"), Some("settings.dayNightHint"), seg(&DAY_NIGHT, |s| s.auto_theme.clone(), |s, v| s.auto_theme = v.into(), |l, v| tr(l, day_night_key(v)).into()));
    b.row(K("settings.surface"), Some("settings.surfaceDesc"), Ctl::Custom(Custom::Themes)).bare();
    b.row(K("settings.oldThemes"), Some("settings.oldThemesHint"), Ctl::Custom(Custom::OldThemes)).bare();

    b.sec(En("Glass"), None);
    b.row(K("settings.glassStyle"), Some("settings.glassStyleHint"), Ctl::Custom(Custom::GlassStyle)).full();
    // Same ranges as SettingsModal's dials and the core's load-time clamps (8..34 px, 50..200 %).
    b.row(K("settings.frost"), Some("settings.frostHint"), slider!(glass_frost_level, 0.0, 1.0, 0.05, pct));
    b.row(K("settings.refraction"), Some("settings.refractionHint"), slider!(glass_refraction, 0.5, 2.0, 0.05, pct));
    b.row(K("settings.glassTint"), None, Ctl::Custom(Custom::Tints)).full();

    b.sec(En("Color and font"), None);
    b.row(K("settings.accent"), None, Ctl::Dots { values: &ACCENTS, get: |s| s.accent.to_ascii_uppercase(), set: |s, v| s.accent = v.into() });
    b.row(En("Any color"), None, Ctl::Slider { get: accent_hue, set: |s, v| s.accent = hue_hex(v), min: 0.0, max: 359.0, step: 1.0, fmt: deg }).sub();
    b.row(K("settings.accentWindows"), Some("settings.accentWindowsHint"), toggle!(accent_windows)).sub();
    b.row(K("settings.barText"), None, Ctl::Dots { values: &BAR_TEXTS, get: |s| s.bar_text.to_ascii_uppercase(), set: |s, v| s.bar_text = v.into() });
    b.custom(K("settings.font"), Custom::Font);

    b.sec(En("Size and shape"), None);
    b.row(
        K("settings.size"),
        None,
        seg(
            DOCK_SIZE_PRESETS,
            |s| s.size.split_once('/').map_or(s.size.as_str(), |(size, _)| size).into(),
            set_dock_size_preset,
            |l, v| dk(l, &format!("size.{v}"), v),
        ),
    );
    b.row(
        K("settings.dockHeight"),
        None,
        Ctl::Slider { get: Settings::dock_content_height, set: set_dock_height_from_dial, min: MIN_BAR_HEIGHT, max: MAX_BAR_HEIGHT, step: 1.0, fmt: px },
    );
    b.row(
        K("settings.dockExtraHeight"),
        None,
        Ctl::Slider { get: Settings::dock_extra_height, set: Settings::set_dock_extra_height, min: 0.0, max: MAX_BAR_EXTRA, step: 1.0, fmt: px },
    );
    b.row(K("settings.dockRadius"), Some("settings.dockRadiusHint"), slider!(dock_radius, 8.0, 34.0, 1.0, px));
    b.row(K("settings.barOutline"), None, toggle!(bar_outline));
    b.row(K("sysmenu.clear"), Some("settings.clearHint"), toggle!(clear_mode));

    b.sec(En("Icon motion"), None);
    b.row(K("sysmenu.bulge"), Some("sysmenu.bulgeHint"), toggle!(glass_bulge));
    b.row(K("settings.iconMagnify"), Some("settings.iconMagnifyHint"), toggle!(icon_magnify));
    b.row(K("settings.iconMagnifyInPlace"), Some("settings.iconMagnifyInPlaceHint"), toggle!(icon_magnify_in_place)).sub().when(|s| s.icon_magnify);
    b.row(K("settings.dimMinimized"), Some("settings.dimMinimizedHint"), toggle!(dim_minimized));
    b.row(K("settings.minimizedOpacity"), None, slider!(minimized_opacity, 0.2, 1.0, 0.04, pct)).sub().when(|s| s.dim_minimized);

    b.sec(Native(Text::StartButton), None);
    b.row(En("Icon"), None, Ctl::Actions(&[(K("startbtn.change"), Cmd::StartImage), (K("startbtn.windows"), Cmd::UseWindowsLogo), (K("startbtn.reset"), Cmd::ResetStartImage)]));
    b.row(K("frame.fit"), None, seg(&["cover", "contain"], |s| s.start_button_fit.clone(), |s, v| s.start_button_fit = v.into(), |l, v| dk(l, &format!("frame.{v}"), v)));
    b.row(Native(Text::ButtonWidth), None, slider!(start_button_width, 1.0, 20.0, 0.25, |l, v| format!("×{}", format::max_decimal(l, v, 2))));

    b.sec(En("More"), None);
    b.row(Label::PerScreen, Some("settings.perScreenHint"), toggle!(bars_per_screen));
    b.row(K("sysmenu.captureVisible"), Some("sysmenu.captureVisibleHint"), toggle!(capture_visible));
    b.row(K("settings.screenshotDock"), Some("settings.screenshotDockHint"), toggle!(screenshot_dock)).sub().when(|s| !s.capture_visible);
    b.row(K("settings.legacy"), Some("settings.legacyHint"), Ctl::Toggle(|s| s.legacy_mode, set_legacy));

    // ------------------------------------------------ Dock
    b.tab = Tab::Dock;
    b.sec(En("Position and style"), None);
    b.custom(En("Editing"), Custom::Screens);
    b.row(K("settings.position"), Some("settings.dragHint"), seg(&["bottom", "top", "left", "right"], |s| s.position.clone(), |s, v| s.position = v.into(), |l, v| dk(l, &format!("menu.{v}"), v)));
    b.row(K("settings.dockSnap"), None, toggle!(dock_snap));
    b.row(K("settings.dockOffset"), Some("settings.dockOffsetHint"), Ctl::Slider { get: |s| s.dock_offset.min(48.0), set: |s, v| s.dock_offset = v, min: 0.0, max: 48.0, step: 1.0, fmt: px });
    b.row(
        K("settings.barStyle"),
        Some("settings.barStyleHint"),
        seg(
            &["floating", "full", "adaptive"],
            |s| (if s.adaptive_bar { "adaptive" } else if s.full_width { "full" } else { "floating" }).into(),
            |s, v| (s.full_width, s.adaptive_bar) = (v == "full", v == "adaptive"),
            |l, v| {
                tr(l, match v {
                    "full" => "settings.barFull",
                    "adaptive" => "settings.barAdaptive",
                    _ => "settings.barFloating",
                })
                .into()
            },
        ),
    );
    b.row(K("settings.adaptiveKeepStretched"), Some("settings.adaptiveKeepStretchedHint"), toggle!(adaptive_keep_stretched)).sub().when(|s| s.adaptive_bar);
    b.row(K("settings.adaptiveSplitStretch"), Some("settings.adaptiveSplitStretchHint"), toggle!(adaptive_split_stretch)).sub().when(|s| s.adaptive_bar);

    b.sec(En("Show and hide"), None);
    b.row(
        K("settings.visibility"),
        Some("settings.autoHideDockHint"),
        seg(
            &["always", "auto"],
            |s| {
                // Desktop-only has its own toggle below. Leave Always visible available to click.
                if s.auto_hide_dock { "auto" } else if s.desktop_only { "desktop" } else { "always" }.into()
            },
            |s, v| {
                // An auto-hiding bar keeps no band of the screen: picking it gives the reserve up, and the other way round.
                s.auto_hide_dock = v == "auto";
                if s.auto_hide_dock {
                    s.window_overlap = "float".into();
                } else {
                    s.desktop_only = false;
                }
            },
            |l, v| tr(l, if v == "auto" { "settings.autoHideShort" } else { "settings.alwaysVisible" }).into(),
        ),
    );
    b.row(
        K("settings.autoHideStyle"),
        None,
        seg(&["slide", "scale", "fade"], |s| s.auto_hide_style.clone(), |s, v| s.auto_hide_style = v.into(), |l, v| {
            tr(l, match v {
                "fade" => "settings.autoHideFade",
                "scale" => "settings.autoHideScale",
                _ => "settings.autoHideSlide",
            })
            .into()
        }),
    )
    .sub()
    .when(|s| s.auto_hide_dock || s.desktop_only);
    b.row(K("settings.desktopOnly"), Some("settings.desktopOnlyHint"), toggle!(desktop_only));
    b.row(K("settings.hideFullscreen"), Some("settings.hideFullscreenHint"), toggle!(hide_on_fullscreen));
    b.row(K("settings.hideMaximized"), None, toggle!(hide_on_maximized));

    b.sec(En("Windows and screens"), None);
    b.row(
        K("settings.windowOverlap"),
        Some("settings.windowOverlapHint"),
        seg(&["float", "reserve"], |s| s.window_overlap.clone(), |s, v| {
            s.window_overlap = v.into();
            if v == "reserve" {
                s.auto_hide_dock = false;
            }
        }, |l, v| tr(l, if v == "reserve" { "settings.overlapReserve" } else { "settings.overlapFloat" }).into()),
    );
    b.row(K("settings.windowGap"), Some("settings.windowGapHint"), slider!(window_gap, 0.0, 48.0, 1.0, px)).sub().when(|s| s.reserves_space() && s.taskbar_mode != "native");
    b.row(K("settings.allMonitors"), Some("settings.allMonitorsHint"), toggle!(dock_all_monitors));
    b.row(K("settings.glassAllMonitors"), Some("settings.glassAllMonitorsHint"), toggle!(glass_all_monitors)).sub().when(|s| s.dock_all_monitors);
    b.row(K("settings.keepOtherScreens"), Some("settings.keepOtherScreensHint"), toggle!(keep_other_screens)).sub().when(|s| s.dock_all_monitors && (s.hide_on_fullscreen || s.game_mode));

    b.sec(En("App icons"), None);
    b.row(K("settings.splitOpenApps"), Some("settings.splitOpenAppsHint"), toggle!(split_open_apps));
    b.row(K("settings.appsScope"), Some("settings.appsScopeHint"), seg(&["all", "monitor"], |s| s.apps_scope.clone(), |s, v| s.apps_scope = v.into(), |l, v| dk(l, &format!("settings.appsScope.{v}"), v)));
    b.row(
        K("settings.appsMax"),
        Some("settings.appsMaxHint"),
        seg(&["0", "4", "6", "8", "10", "12"], |s| s.apps_max.to_string(), |s, v| s.apps_max = v.parse().unwrap_or(0), |l, v| if v == "0" { tr(l, "settings.appsMax.all").into() } else { v.into() }),
    );
    b.row(K("settings.appPreviewControls"), Some("settings.appPreviewControlsHint"), toggle!(app_preview_controls));
    b.row(K("settings.appAttentionFlash"), None, toggle!(app_attention_flash));
    b.row(
        K("settings.attentionStyle"),
        None,
        seg(&["flash", "bounce"], |s| s.app_attention_style.clone(), |s, v| s.app_attention_style = v.into(), |l, v| {
            tr(l, if v == "bounce" { "settings.attentionBounce" } else { "settings.attentionFlash" }).into()
        }),
    )
    .sub()
    .when(|s| s.app_attention_flash);

    b.sec(K("settings.taskbar"), Some("settings.taskbarDesc"));
    b.row(
        K("settings.nativeTaskbar"),
        None,
        seg(&["completely_hidden", "auto_hide", "native"], |s| s.taskbar_mode.clone(), |s, v| s.taskbar_mode = v.into(), |l, v| {
            tr(l, match v {
                "completely_hidden" => "settings.taskbar.hidden",
                "auto_hide" => "settings.taskbar.autoHide",
                _ => "settings.taskbar.keep",
            })
            .into()
        }),
    );
    b.row(K("settings.desktopDoubleClickIcons"), None, toggle!(desktop_double_click_icons));

    // ------------------------------------------------ Widgets
    b.tab = Tab::Widgets;
    b.sec(En("Widgets on the bar"), None);
    b.custom(En("Editing"), Custom::Screens);
    b.row(K("settings.addWidgets"), Some("settings.addWidgetsDesc"), Ctl::Actions(&[(K("menu.addWidgets"), Cmd::Picker)]));
    b.row(K("settings.lockWidgets"), Some("settings.lockWidgetsHint"), toggle!(lock_widgets));
    b.row(K("settings.lockBarSize"), Some("settings.lockBarSizeHint"), toggle!(lock_bar_size));
    b.row(K("settings.autoBalanceSearch"), Some("settings.autoBalanceSearchHint"), toggle!(auto_balance_search));
    b.row(K("settings.volumeStep"), None, slider!(volume_step, 1.0, 20.0, 1.0, |_, v| format!("{} %", v.round())));

    b.sec(En("Hidden icons"), None);
    b.row(
        Label::TrayIconSize,
        None,
        seg(
            &["small", "medium", "large"],
            |s| s.tray_icon_size.clone(),
            |s, v| s.tray_icon_size = v.into(),
            |l, v| {
                tray_size_text(
                    l,
                    match v {
                        "small" => 1,
                        "large" => 3,
                        _ => 2,
                    },
                )
                .into()
            },
        ),
    );
    b.custom(En("Exact size"), Custom::TraySize).sub();
    b.row(Label::TrayFlyout(0), None, toggle!(tray_flyout_follow_bar));
    b.row(Label::TrayFlyout(1), None, slider!(tray_flyout_scale, MIN_TRAY_FLYOUT_SCALE, MAX_TRAY_FLYOUT_SCALE, 0.05, pct)).sub().when(|s| !s.tray_flyout_follow_bar);

    b.sec(K("settings.quickToggles"), None);
    macro_rules! qt {
        ($id:literal, $label:expr) => {
            b.row($label, None, Ctl::Toggle(|s| s.quick_toggles.iter().any(|x| x == $id), |s, v| {
                s.quick_toggles.retain(|x| x != $id);
                if v {
                    // Kept in the catalogue's order.
                    s.quick_toggles.push($id.into());
                    let order = |x: &String| crate::widgets::system::QUICK_TOGGLES.iter().position(|q| q == x).unwrap_or(99);
                    s.quick_toggles.sort_by_key(order);
                }
            }))
            .half = true
        };
    }
    qt!("wifi", Raw("Wi-Fi"));
    qt!("bluetooth", Raw("Bluetooth"));
    qt!("hotspot", K("settings.toggleHotspot"));
    qt!("focus", K("settings.toggleFocus"));
    qt!("mic", K("settings.toggleMic"));
    qt!("saver", K("settings.toggleSaver"));
    qt!("dark", K("settings.toggleDark"));

    b.sec(K("settings.weather"), Some("settings.weatherDesc"));
    b.custom(K("weather.searchCity"), Custom::Weather);
    b.row(K("settings.cityLabel"), None, Ctl::Text(text!("Paris", providers.weather_city), 240.0));
    b.row(
        K("settings.latLon"),
        None,
        Ctl::Pair(number!("48.85", -90.0, 90.0, f64, providers.weather_latitude), number!("2.35", -180.0, 180.0, f64, providers.weather_longitude), [116.0, 116.0]),
    );
    b.row(
        K("settings.units"),
        None,
        seg(&["c", "f"], |s| (if s.providers.weather_fahrenheit { "f" } else { "c" }).into(), |s, v| s.providers.weather_fahrenheit = v == "f", |_, v| (if v == "f" { "°F" } else { "°C" }).into()),
    );

    b.sec(K("settings.worldClocks"), Some("settings.worldClocksDesc"));
    const CLOCK: [f32; 2] = [96.0, 176.0];
    b.row(Clock(0), None, Ctl::Pair(Field { get: clock_label::<0>, set: set_clock_label::<0>, placeholder: "NYC" }, Field { get: clock_zone::<0>, set: set_clock_zone::<0>, placeholder: "America/New_York" }, CLOCK));
    b.row(Clock(1), None, Ctl::Pair(Field { get: clock_label::<1>, set: set_clock_label::<1>, placeholder: "LDN" }, Field { get: clock_zone::<1>, set: set_clock_zone::<1>, placeholder: "Europe/London" }, CLOCK));
    b.row(Clock(2), None, Ctl::Pair(Field { get: clock_label::<2>, set: set_clock_label::<2>, placeholder: "TYO" }, Field { get: clock_zone::<2>, set: set_clock_zone::<2>, placeholder: "Asia/Tokyo" }, CLOCK));

    b.sec(K("settings.pomodoro"), None);
    b.row(K("settings.pomodoroMinutes"), None, Ctl::Pair(number!("25", 1, 180, u32, pomodoro_focus_minutes), number!("5", 1, 60, u32, pomodoro_break_minutes), [86.0, 86.0]));

    // ------------------------------------------------ Modules and recipes
    b.tab = Tab::Modules;
    b.sec(K("recipes.title"), Some("recipes.desc"));
    b.custom(K("recipes.saveCurrent"), Custom::SaveRecipe);
    b.custom(En("My recipes"), Custom::Presets).bare();
    b.custom(En("Starter recipes"), Custom::Recipes).bare();
    b.sec(K("modules.title"), Some("modules.desc"));
    b.custom(K("modules.title"), Custom::Modules).bare();

    // ------------------------------------------------ General
    b.tab = Tab::General;
    b.sec(En("Language and time"), None);
    b.row(K("settings.language"), Some("settings.languageHint"), seg(&LANG_CODES, |s| Lang::parse(&s.language).code().into(), |s, v| s.language = v.into(), |_, v| lang_name(v).into()));
    b.row(
        K("settings.dateFormat"),
        Some("settings.dateFormatHint"),
        seg(&["auto", "dmy", "mdy", "ymd"], |s| s.date_format.clone(), |s, v| s.date_format = v.into(), |l, v| match v {
            "dmy" => "DD/MM/YYYY".into(),
            "mdy" => "MM/DD/YYYY".into(),
            "ymd" => "YYYY-MM-DD".into(),
            _ => tr(l, "settings.timeAuto").into(),
        }),
    );
    b.row(
        K("settings.timeFormat"),
        Some("settings.timeFormatHint"),
        seg(&["auto", "12h", "24h"], |s| s.time_format.clone(), |s, v| s.time_format = v.into(), |l, v| {
            tr(l, match v {
                "12h" => "settings.time12",
                "24h" => "settings.time24",
                _ => "settings.timeAuto",
            })
            .into()
        }),
    );
    b.row(K("settings.showSeconds"), Some("settings.showSecondsHint"), toggle!(show_seconds));
    b.sec(En("Startup and notices"), None);
    b.row(K("settings.launchAtLogin"), None, toggle!(launch_at_login));
    b.row(K("settings.dnd"), Some("settings.dndHint"), toggle!(do_not_disturb));
    b.row(K("settings.setupGuide"), Some("settings.setupGuideHint"), Ctl::Actions(&[(K("settings.replaySetup"), Cmd::Wizard)]));

    // ------------------------------------------------ Shortcuts
    b.tab = Tab::Keys;
    b.sec(En("Windows key"), None);
    // One lone Win press cannot do both.
    b.row(
        K("settings.winKeyMenu"),
        Some("settings.winKeyMenuHint"),
        Ctl::Toggle(|s| s.win_key_menu, |s, v| {
            s.win_key_menu = v;
            s.win_key_search &= !v;
        }),
    );
    b.row(
        K("settings.winKeySearch"),
        Some("settings.winKeySearchHint"),
        Ctl::Toggle(|s| s.win_key_search, |s, v| {
            s.win_key_search = v;
            s.win_key_menu &= !v;
        }),
    );
    b.row(K("settings.winKeyOpensSearch"), Some("settings.winKeyOpensSearchHint"), toggle!(win_key_opens_search));
    b.sec(En("Alt + Tab and search"), None);
    b.row(K("settings.altTab"), Some("settings.altTabHint"), toggle!(alt_tab));
    b.row(K("settings.altTabHover"), None, toggle!(alt_tab_hover)).sub().when(|s| s.alt_tab);
    b.row(K("settings.searchHotkey"), Some("settings.searchHotkeyHint"), toggle!(search_hotkey));
    b.row(K("settings.adminKeys"), Some("settings.adminKeysHint"), toggle!(admin_keys)).when(|s| s.alt_tab || s.win_key_menu);
    b.sec(En("Quick reference"), None);
    b.row(En("Open the Airybar menu"), None, Ctl::Keys(&[Raw("Win")]));
    b.row(En("Open search"), None, Ctl::Keys(&[Raw("Alt"), En("Space")]));
    b.row(K("settings.restoreNow"), None, Ctl::Keys(&[Raw("Ctrl"), Raw("Alt"), Raw("Shift"), Raw("R")]));

    // ------------------------------------------------ Performance
    b.tab = Tab::Performance;
    b.sec(En("Power and games"), None);
    b.row(K("settings.gameMode"), None, toggle!(game_mode));
    b.row(K("settings.ecoMode"), Some("settings.ecoModeHint"), toggle!(eco_mode));
    b.sec(K("settings.gpu"), Some("settings.gpuHint"));
    b.row(
        K("settings.gpuMode"),
        None,
        seg(
            &["auto", "integrated", "discrete"],
            |s| s.gpu_preference.clone(),
            |s, v| s.gpu_preference = v.into(),
            |l, v| tr(l, match v { "integrated" => "settings.gpuIntegrated", "discrete" => "settings.gpuDiscrete", _ => "settings.gpuAuto" }).into(),
        ),
    );
    b.row(K("settings.gpuActive"), None, Ctl::Info(|_| crate::diag::gpu_line(), None));

    // ------------------------------------------------ Advanced
    b.tab = Tab::Advanced;
    b.sec(K("settings.data"), None);
    b.row(K("settings.pollMinutes"), None, Ctl::Text(number!("5", 1, 120, u32, providers.poll_minutes), 72.0));
    b.row(K("settings.storage"), Some("settings.storageHint"), Ctl::Info(|_| data_dir(), Some((K("report.open"), Cmd::DataFolder))));
    // Portable JSON layout/config export & import using native COM file dialogs.
    b.row(En("Portable layout backup"), None, Ctl::Actions(&[(En("Export layout…"), Cmd::ExportLayout), (En("Import layout…"), Cmd::ImportLayout)]));
    // shortcut: the capture status is the core's English diagnostic line, as in the Tauri app.
    b.row(K("settings.glassCapture"), Some("settings.glassCaptureHint"), Ctl::Info(|_| graphics::status(), None));
    b.sec(En("Recovery"), None);
    b.row(K("settings.restoreNow"), Some("settings.restoreNowHint"), Ctl::Actions(&[(K("common.restore"), Cmd::Restore)]));
    b.row(K("settings.restoreQuit"), None, Ctl::Actions(&[(K("common.quit"), Cmd::Quit)]));

    // ------------------------------------------------ About
    b.tab = Tab::About;
    b.sec(Raw("Airybar"), None);
    // The version this build is (updates are installed by hand: Airybar does not check for them).
    b.custom(Native(Text::About), Custom::About).bare();
    // The upstream project's MIT notice (LICENSE).
    b.row(En("License"), None, Ctl::Info(|_| "MIT · Based on Lucent Obsidian, Copyright (c) 2026 Ayoub-Yone".into(), None));
    b.t
}

/// A row's title.
fn row_title(lang: Lang, i: usize) -> String {
    table().rows[i].label.text(lang)
}

/// What a row also answers to: the names of the choices it shows as pictures or behind a click.
fn row_words(lang: Lang, row: &Row) -> Vec<String> {
    let Ctl::Custom(k) = row.ctl else { return Vec::new() };
    match k {
        Custom::Themes => THEMES.iter().map(|v| theme_name(lang, v)).chain(["settings.dayTheme", "settings.nightTheme"].map(|k| tr(lang, k).into())).collect(),
        Custom::GlassStyle => style_labels(lang),
        Custom::Tints => tint_names(lang),
        Custom::Font => lucent_render::FONTS.map(String::from).to_vec(),
        Custom::Recipes => RECIPES.iter().map(|r| r.name(lang)).collect(),
        Custom::Modules => picker::CATALOG.iter().map(|d| picker::name(lang, d).into()).collect(),
        _ => Vec::new(),
    }
}

/// Rows matching the sidebar search, best first: titles, hints, choices and section names, in `lang` and English.
fn search(lang: Lang, q: &str) -> Vec<usize> {
    let tb = table();
    // Not a setting, or not always there.
    let all: Vec<usize> = (0..tb.rows.len()).filter(|&i| !matches!(tb.rows[i].ctl, Ctl::Custom(Custom::Screens | Custom::Stage | Custom::Presets))).collect();
    let mut hits = lucent_core::search::filter(all, q, |&i| {
        let r = &tb.rows[i];
        let sec = tb.secs[r.sec].title;
        let mut v = vec![row_title(lang, i), row_title(Lang::En, i), sec.text(lang), sec.text(Lang::En)];
        if let Some(h) = r.hint {
            v.push(tr(lang, h).into());
            v.push(tr(Lang::En, h).into());
        }
        // « wifi » finds « Wi-Fi ».
        v.extend(v[..2].iter().filter(|t| t.contains('-')).map(|t| t.replace('-', "")).collect::<Vec<_>>());
        v.extend(row_words(lang, r));
        v.extend(row_words(Lang::En, r));
        v
    });
    // One entry per title and section (« Restore the taskbar now » is a button and a shortcut).
    let mut seen = std::collections::HashSet::new();
    hits.retain(|&i| seen.insert((row_title(lang, i), tb.rows[i].tab, tb.rows[i].sec)));
    hits.truncate(30);
    hits
}

// ---------------------------------------------------------------- the panel

/// What Settings needs to read besides the settings.
struct Ctx<'a> {
    lang: Lang,
    data: &'a Data,
}

/// What a frame of Settings asked of the app.
pub enum Do {
    /// Appearance now edits this bar (0 = all bars).
    Target(usize),
    Picker,
    Wizard,
    RestoreTaskbar,
    Quit,
    /// A recipe's layout, to save and load.
    Layout(Vec<Item>),
    Preset(String, Option<Box<Settings>>),
    /// Portable JSON layout/settings export dialog request (owner HWND).
    ExportLayout(isize),
    /// Portable JSON layout/settings import dialog request (owner HWND).
    ImportLayout(isize),
    /// Open (and keep open) the real Hidden Icons flyout on the dock while adjusting its icon size.
    PreviewTray,
}

pub struct Out {
    pub frame: Frame,
    /// The settings after this frame's edits, to save and apply.
    pub changed: Option<Settings>,
    pub close: bool,
    pub cmds: Vec<Do>,
}

#[derive(Default)]
struct Pending {
    changed: bool,
    close: bool,
    cmds: Vec<Do>,
    acts: Vec<Act>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Focus {
    Search,
    Preset,
    /// A text field: row, which of a pair.
    Field(usize, u8),
    Place(Custom),
    Modules,
}

/// A city found by the place search.
enum Place {
    City { name: String, lat: f64, lon: f64 },
}

/// A row's height, whether its control is under its label, the control's size and the label's width.
#[derive(Clone, Copy, Debug)]
struct Geo {
    h: f32,
    below: bool,
    ctl: (f32, f32),
    label_w: f32,
}

/// A section as laid out: `y`s from the top of the page's list.
struct Block {
    sec: usize,
    top: f32,
    title: Option<f32>,
    desc: Vec<String>,
    /// Row, its sizes, its rect.
    rows: Vec<(usize, Geo, [f32; 4])>,
}

/// The hints break at this width, however wide the window.
const HINT_W: f32 = 440.0;
const DOT: f32 = 24.0;
const SWATCH: [f32; 2] = [50.0, 28.0];
/// A swatch with its name.
const CELL_H: f32 = 62.0;
const GLASS_CELL: f32 = 73.0;
const STAGE_H: f32 = 150.0;

/// The day's or the night's theme; one never picked is what turning the two on gives (`appearance::sync_day_night`).
fn day_or_night(s: &Settings, night: bool) -> &str {
    let day = if s.day_theme.is_empty() { s.theme.as_str() } else { &s.day_theme };
    match (night, s.night_theme.is_empty()) {
        (false, _) => day,
        (true, false) => &s.night_theme,
        (true, true) => if day == "obsidian" { "black" } else { "obsidian" },
    }
}

/// `most` swatches on a line `w` wide, or half as many when a name does not fit under its own.
fn cols(ui: &mut Ui, names: &[String], w: f32, most: usize) -> usize {
    let room = (w + 6.0) / most as f32;
    if names.iter().any(|n| ui.measure(n, 12.0, 600) > room) { most / 2 } else { most }
}

fn theme_names(lang: Lang, ids: &[&str]) -> Vec<String> {
    ids.iter().map(|v| theme_name(lang, v)).collect()
}

fn tint_names(lang: Lang) -> Vec<String> {
    TINTS.iter().map(|v| dk(lang, &format!("tint.{v}"), v)).collect()
}

fn grid_h(n: usize, cols: usize) -> f32 {
    n.div_ceil(cols) as f32 * (CELL_H + 8.0) - 8.0
}

fn grid_cell(r: [f32; 4], n: usize, cols: usize) -> [f32; 4] {
    let w = (r[2] - 6.0 * (cols - 1) as f32) / cols as f32;
    [r[0] + (n % cols) as f32 * (w + 6.0), r[1] + (n / cols) as f32 * (CELL_H + 8.0), w, CELL_H]
}

fn style_labels(lang: Lang) -> Vec<String> {
    STYLE_IDS.iter().map(|v| dk(lang, &format!("style.{v}"), if *v == "aura" { "Aura" } else { v })).collect()
}

fn button_w(ui: &mut Ui, label: &str) -> f32 {
    ui.measure(label, 13.0, 600).ceil() + 28.0
}

/// Buttons in a row at most `w` wide, on more lines when they do not fit: their rects from (0, 0), and the size.
fn button_layout(ui: &mut Ui, labels: &[String], w: f32) -> (Vec<[f32; 4]>, (f32, f32)) {
    let (mut x, mut y, mut right) = (0.0f32, 0.0f32, 0.0f32);
    let mut out = Vec::with_capacity(labels.len());
    for l in labels {
        let bw = button_w(ui, l).min(w);
        if x > 0.0 && x + bw > w {
            (x, y) = (0.0, y + FIELD_H + 8.0);
        }
        out.push([x, y, bw, FIELD_H]);
        right = right.max(x + bw);
        x += bw + 8.0;
    }
    (out, (right, y + FIELD_H))
}

/// `Ui::scroll` for a list drawn whole, rows out of view included (the keyboard walks them all): the pointer reaches
/// only what shows, never a row scrolled under the title.
fn listing<T>(ui: &mut Ui, id: u64, area: [f32; 4], content: f32, f: impl FnOnce(&mut Ui, f32) -> T) -> T {
    let away = !inside(area, ui.input.cursor) && ui.input.active.is_none();
    ui.scroll(id, area, content, |ui, off| {
        if !away {
            return f(ui, off);
        }
        let i = &mut ui.input;
        let was = (std::mem::replace(&mut i.cursor, (-1.0e4, -1.0e4)), i.press.take(), i.release.take());
        let out = f(ui, off);
        (ui.input.cursor, ui.input.press, ui.input.release) = was;
        out
    })
}

struct State {
    /// Screens with a bar, and the one Appearance edits (0 = all bars, n = screen n).
    screens: usize,
    target: usize,
    tab: Tab,
    shown_tab: Option<Tab>,
    query: String,
    focus: Option<Focus>,
    edit: String,
    /// Caret of the focused field (one field has the keyboard at a time).
    caret: Caret,
    /// The focused control this frame: a press outside it commits the edit and blurs.
    zone: Option<[f32; 4]>,
    refocused: bool,
    grip: [f32; 4],
    /// Everything drawn this frame that answers the pointer: a press outside all of them drags the window.
    hot: Vec<[f32; 4]>,
    jump: Option<usize>,
    flash: Option<(usize, Instant)>,
    place: String,
    place_due: Option<Instant>,
    modules: String,
    preset_name: String,
    presets: crate::presets::Presets,
    preset_error: bool,
    remove_preset: Option<String>,
    /// The starter recipe asked about, over the window.
    confirm: Option<usize>,
    /// The open list of fonts: its button's rect.
    menu: Option<[f32; 4]>,
    /// The keyboard focus from before the menu or the question.
    back: Option<usize>,
    /// Which of the two themes Appearance edits: the night's? None before the first frame.
    night: Option<bool>,
    old_open: bool,
    /// The section tab clicked last, and where that scrolled to.
    section: Option<(usize, f32)>,
    k: Skin,
    hwnd: isize,
    /// Wrapped lines by text and width (hints, descriptions): measured once.
    wraps: HashMap<(String, u32), Vec<String>>,
}

pub struct SettingsPanel {
    pub panel: Panel,
    st: State,
    /// Draw again then (a search debounce, the end of a jump outline).
    pub wake: Option<Instant>,
    access: crate::a11y::Access,
}

impl SettingsPanel {
    /// Centred on `work` (the main dock's monitor work area, physical px), at most 1000 x 680 CSS px.
    #[allow(clippy::too_many_arguments)]
    pub fn new(event_loop: &ActiveEventLoop, gpus: &mut Vec<Gpu>, work: RECT, scale: f64, lang: Lang, topmost: bool, tab: Tab) -> Result<SettingsPanel, String> {
        let room = |a: i32, b: i32| ((b - a) as f64 / scale) as f32 - 40.0;
        let card = (W.min(room(work.left, work.right)).max(640.0), H.min(room(work.top, work.bottom)).max(420.0));
        let (w, h) = ((card.0 as f64 * scale) as i32, (card.1 as f64 * scale) as i32);
        let pos = ((work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2);
        let mut panel = Panel::new(event_loop, gpus, pos, card, RADIUS, lang, "LucentObsidianSettings", false)?;
        panel.set_topmost(topmost);
        // Screen readers: the adapter must exist before the window is first shown.
        let access = crate::a11y::Access::new(event_loop, &panel.window);
        panel.show();
        // Text fields take the keyboard: Settings may be activated while it is open.
        crate::overlay::set_focusable(panel.hwnd, true);
        let hwnd = panel.hwnd.0 as isize;
        let st = State::new(tab, hwnd);
        Ok(SettingsPanel { panel, st, wake: None, access })
    }

    pub fn set_presets(&mut self, result: Result<crate::presets::Presets, String>) {
        self.st.preset_error = result.is_err();
        if let Ok(presets) = result {
            self.st.presets = presets;
            self.st.preset_name.clear();
            self.st.remove_preset = None;
        }
        self.panel.redraw();
    }

    /// The screens with a bar, and the bar these settings edit (0 = all).
    pub fn set_screens(&mut self, screens: usize, target: usize) {
        if (self.st.screens, self.st.target) != (screens, target) {
            (self.st.screens, self.st.target) = (screens, target);
            self.panel.redraw();
        }
    }

    /// Whether Settings is currently showing the Widgets tab.
    pub fn on_widgets_tab(&self) -> bool {
        self.st.tab == Tab::Widgets
    }

    /// Opened again (another « Settings »): to the front, on that tab.
    pub fn show_tab(&mut self, tab: Option<Tab>) {
        if let Some(t) = tab {
            self.st.tab = t;
        }
        crate::overlay::set_focusable(self.panel.hwnd, true);
        self.panel.redraw();
    }

    pub fn set_locale(&mut self, lang: Lang) {
        self.st.wraps.clear();
        self.panel.set_locale(lang);
    }

    /// Input for the Settings window; a press on the title drags it.
    pub fn window_event(&mut self, event: &WindowEvent, key: Option<KeyIn>) {
        self.access.event(&self.panel.window, event);
        if let WindowEvent::Moved(p) = event {
            self.panel.moved((p.x, p.y));
            return;
        }
        if self.panel.dragged(event, key.as_ref()) {
            return;
        }
        // Windows went light or dark: this window may follow it.
        if matches!(event, WindowEvent::ThemeChanged(_)) {
            return self.panel.redraw();
        }
        if let WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } = event {
            // The name and an 8 px rim along every edge of the card move the window.
            let (c, (w, h)) = (self.panel.input.cursor, self.panel.card);
            let rim = !inside([crate::dock::PAD + 8.0, crate::dock::PAD + 8.0, w - 16.0, h - 16.0], c);
            // Every empty spot moves it too (the title, the gaps, the sidebar below the pages).
            let empty = !self.st.hot.iter().any(|&r| inside(r, c));
            if rim || empty || inside(self.st.grip, c) {
                self.panel.start_drag();
                return;
            }
        }
        if self.panel.window_event(event, key) {
            self.panel.redraw();
        }
    }

    /// `style.settings` = the app's; `data` = the main dock's (city search results).
    pub fn draw(&mut self, style: &Style, data: &Data) -> Out {
        let lang = style.lang;
        let mut s = style.settings.clone();
        let mut p = Pending::default();
        // The screen reader focused or pressed a control.
        if let Ok(mut q) = self.access.requests.lock() {
            for (i, click) in q.drain(..) {
                self.panel.input.kb_focus = Some(i);
                self.panel.input.kb_activate |= click;
            }
        }
        for k in std::mem::take(&mut self.panel.input.keys) {
            if self.st.modal() && k == KeyIn::Escape {
                self.st.close_modal(&mut self.panel.input);
                continue;
            }
            // No field typing: Tab / Shift+Tab walk the controls, Space / Enter press, Left / Right move a slider.
            if self.st.focus.is_none() {
                let inp = &mut self.panel.input;
                let n = inp.kb_total.max(1);
                match &k {
                    KeyIn::Tab => { inp.kb_focus = Some(inp.kb_focus.map_or(0, |i| (i + 1) % n)); continue; }
                    KeyIn::BackTab => { inp.kb_focus = Some(inp.kb_focus.map_or(n - 1, |i| (i + n - 1) % n)); continue; }
                    KeyIn::Enter if inp.kb_focus.is_some() => { inp.kb_activate = true; continue; }
                    KeyIn::Text(t) if t == " " && inp.kb_focus.is_some() => { inp.kb_activate = true; continue; }
                    KeyIn::Left if inp.kb_focus.is_some() => { inp.kb_step = -1.0; continue; }
                    KeyIn::Right if inp.kb_focus.is_some() => { inp.kb_step = 1.0; continue; }
                    KeyIn::Escape if inp.kb_focus.is_some() => { inp.kb_focus = None; continue; }
                    _ => {}
                }
            }
            self.st.key(k, &mut s, &mut p, lang);
        }
        // Its own look, whatever the bar's theme is, with the user's accent.
        self.st.k = skin::skin(look_dark(&s), &s.accent);
        let theme = self.st.k.theme();
        let look = Style { settings: style.settings, theme: &theme, size: style.size, lang };
        let st = &mut self.st;
        let mut frame = self.panel.draw(&look, data, |ui, r| st.paint(ui, r, &mut s, data, &mut p, lang));
        frame.acts.append(&mut p.acts);
        let title = lucent_core::i18n::ui_dyn(lang, "settings.title").unwrap_or("Airybar");
        self.access.update(title, &frame.a11y, self.panel.scale, self.panel.input.kb_focus);
        // A click's effect may show above it (the page picked in the sidebar): one more frame.
        if frame.moving || p.changed || frame.wake.is_some_and(|w| w <= 0.0) {
            self.panel.redraw();
        }
        self.wake = [self.st.place_due, self.st.flash.map(|(_, at)| at + FLASH)].into_iter().flatten().min();
        Out { frame, changed: p.changed.then_some(s), close: p.close, cmds: p.cmds }
    }
}

/// Whether the window is dark now: as picked, else like Windows' apps.
fn look_dark(s: &Settings) -> bool {
    match s.settings_look.as_str() {
        "light" => false,
        "dark" => true,
        _ => lucent_core::win32::color_mode::dark().unwrap_or(false),
    }
}

/// `text` broken into lines at most `w` wide (weight 400).
pub fn wrap_lines(ui: &mut Ui, text: &str, size: f32, w: f32) -> Vec<String> {
    ui.wrap(text, size, 400, w)
}

/// Pill widths laid out on lines at most `w` wide: (offset, line) per pill, and the number of lines.
fn wrap(widths: &[f32], w: f32) -> (Vec<(f32, usize)>, usize) {
    let (mut x, mut line) = (0.0f32, 0usize);
    let mut out = Vec::with_capacity(widths.len());
    for &pw in widths {
        if x > 0.0 && x + pw > w {
            x = 0.0;
            line += 1;
        }
        out.push((x, line));
        x += pw + 6.0;
    }
    (out, line + 1)
}

fn pill_w(ui: &mut Ui, label: &str, dot: bool) -> f32 {
    if label.is_empty() {
        return PILL_H;
    }
    ui.measure(label, 12.0, 500) + 24.0 + if dot { 16.0 } else { 0.0 }
}

/// The 2.x look's white veils and hairlines at alpha `a`: dark on a light theme, where white would not show.
fn veil(t: &theme::Theme, a: f32) -> Rgba {
    let ink = if t.text[0] > 0.5 { 1.0 } else { 0.0 };
    [ink, ink, ink, a]
}

/// A recessed area (sidebar, segmented track): black at alpha `a`, a third of it on a light theme.
fn sink(t: &theme::Theme, a: f32) -> Rgba {
    [0.0, 0.0, 0.0, if t.text[0] > 0.5 { a } else { a / 3.0 }]
}

/// Pills `(label, swatch, on)` in `area`, wrapped onto lines; `end`: a single line packed toward the reading end. The
/// one clicked. For the bar's own cards: the Settings window has its own (`skin`).
/// `seg`: a choice of one on a single line is a 2.x segmented control (one dark track, the pick lit with a hairline).
pub(crate) fn pills_in(ui: &mut Ui, area: [f32; 4], items: &[(String, Option<Rgba>, bool)], end: bool, seg: bool) -> Option<usize> {
    let t = ui.t().clone();
    let widths: Vec<f32> = items.iter().map(|(l, d, _)| pill_w(ui, l, d.is_some())).collect();
    let (pos, lines) = wrap(&widths, area[2]);
    let total = widths.iter().sum::<f32>() + 6.0 * widths.len().saturating_sub(1) as f32;
    let shift = if end && lines == 1 { (area[2] - total).max(0.0) } else { 0.0 };
    let seg = seg && lines == 1;
    if seg {
        let x = ui.at(area, shift - 3.0, total + 6.0);
        ui.quad(Quad::new(x, area[1] - 3.0, total + 6.0, PILL_H + 6.0, sink(&t, 0.22)).radius(PILL_H / 2.0 + 3.0).border(1.0, veil(&t, 0.08)));
    }
    let mut hit = None;
    for (k, ((label, dot, on), (off, line))) in items.iter().zip(pos).enumerate() {
        let w = widths[k];
        let b = [ui.at(area, shift + off, w), area[1] + line as f32 * (PILL_H + 6.0), w, PILL_H];
        if seg {
            if *on {
                ui.quad(Quad::new(b[0], b[1], w, PILL_H, veil(&t, 0.13)).radius(PILL_H / 2.0).border(1.0, veil(&t, 0.16)));
            } else if ui.hovered(b) {
                ui.quad(Quad::new(b[0], b[1], w, PILL_H, veil(&t, 0.05)).radius(PILL_H / 2.0));
            }
        } else {
            let fill = if *on { t.accent } else if ui.hovered(b) { t.card_hover } else { t.track };
            ui.quad(Quad::new(b[0], b[1], w, PILL_H, fill).radius(PILL_H / 2.0));
        }
        let ink = if *on && !seg { theme::ink_on(t.accent) } else if seg && !*on { t.muted } else { t.text };
        let mut start = 0.0;
        if let Some(c) = dot {
            let d = 12.0;
            let dx = if label.is_empty() { (w - d) / 2.0 } else { 11.0 };
            let x = ui.at(b, dx, d);
            ui.quad(Quad::new(x, b[1] + (PILL_H - d) / 2.0, d, d, *c).radius(d / 2.0).border(if *on { 2.0 } else { 1.0 }, with_alpha(ink, if *on { 0.95 } else { 0.3 })));
            start = dx + d - 6.0;
        }
        if !label.is_empty() {
            ui.label(label, 12.0, 500, ui.at(b, start, w - start), w - start, b[1] + PILL_H / 2.0, Align::Center, ink);
        }
        if ui.clicked(b) {
            hit = Some(k);
        }
    }
    hit
}

impl State {
    fn new(tab: Tab, hwnd: isize) -> State {
        State {
            screens: 1,
            target: 0,
            tab,
            shown_tab: None,
            query: String::new(),
            focus: None,
            edit: String::new(),
            caret: Caret::default(),
            zone: None,
            refocused: false,
            grip: [0.0; 4],
            hot: Vec::new(),
            jump: None,
            flash: None,
            place: String::new(),
            place_due: None,
            modules: String::new(),
            presets: Default::default(),
            preset_name: String::new(),
            preset_error: false,
            remove_preset: None,
            confirm: None,
            menu: None,
            back: None,
            night: None,
            old_open: false,
            section: None,
            k: skin::skin(false, ""),
            hwnd,
            wraps: HashMap::new(),
        }
    }

    fn wrap_text(&mut self, ui: &mut Ui, text: &str, size: f32, w: f32) -> Vec<String> {
        let key = (format!("{size}|{text}"), w.to_bits());
        if let Some(l) = self.wraps.get(&key) {
            return l.clone();
        }
        let out = wrap_lines(ui, text, size, w);
        if self.wraps.len() > 600 {
            self.wraps.clear();
        }
        self.wraps.insert(key, out.clone());
        out
    }

    /// To the setting a search found.
    fn go(&mut self, i: usize, lang: Lang) {
        let row = &table().rows[i];
        self.tab = row.tab;
        self.jump = Some(i);
        // A module found by its name: the list comes filtered to it.
        if matches!(row.ctl, Ctl::Custom(Custom::Modules)) {
            let q = self.query.trim();
            let named = picker::search(q, None, lang, &[]).len();
            self.modules = if (1..picker::CATALOG.len() / 2).contains(&named) { q.into() } else { String::new() };
        }
        self.query.clear();
        self.focus = None;
    }

    /// The edit of row `i` into the settings.
    fn commit(&mut self, i: usize, sub: u8, s: &mut Settings, p: &mut Pending) {
        let v = std::mem::take(&mut self.edit);
        let f = match table().rows[i].ctl {
            Ctl::Text(f, _) => f,
            Ctl::Pair(a, b, _) => {
                if sub == 0 {
                    a
                } else {
                    b
                }
            }
            _ => return,
        };
        let before = (f.get)(s);
        (f.set)(s, &v);
        if (f.get)(s) != before {
            p.changed = true;
        }
    }

    /// Focus leaves: a text field keeps its edit.
    fn blur(&mut self, s: &mut Settings, p: &mut Pending) {
        if let Some(Focus::Field(i, sub)) = self.focus {
            self.commit(i, sub, s, p);
        }
        self.focus = None;
    }

    fn save_preset(&mut self, s: &Settings, p: &mut Pending) {
        let name = self.preset_name.trim();
        self.preset_error = name.is_empty() || name.chars().count() > 64 || self.presets.contains_key(name);
        if !self.preset_error {
            self.focus = None;
            p.cmds.push(Do::Preset(name.into(), Some(Box::new(s.clone()))));
        }
    }

    fn focus_on(&mut self, f: Focus, initial: String, s: &mut Settings, p: &mut Pending) {
        if self.focus != Some(f) {
            self.blur(s, p);
            self.focus = Some(f);
            self.edit = initial;
            self.caret = Caret::default();
        }
        self.refocused = true;
    }

    fn key(&mut self, k: KeyIn, s: &mut Settings, p: &mut Pending, lang: Lang) {
        match self.focus {
            Some(Focus::Field(i, sub)) => match k {
                KeyIn::Enter | KeyIn::Tab => {
                    self.commit(i, sub, s, p);
                    self.focus = None;
                }
                KeyIn::Escape => {
                    self.edit.clear();
                    self.focus = None;
                }
                k => {
                    self.caret.key(&mut self.edit, &k);
                }
            },
            Some(f) => {
                if k == KeyIn::Enter {
                    match f {
                        Focus::Search => {
                            if let Some(&i) = search(lang, &self.query).first() {
                                self.go(i, lang);
                            }
                        }
                        Focus::Preset => self.save_preset(s, p),
                        Focus::Place(_) => self.place_due = Some(Instant::now()),
                        _ => {}
                    }
                    return;
                }
                let buf = match f {
                    Focus::Search => &mut self.query,
                    Focus::Preset => &mut self.preset_name,
                    Focus::Place(_) => &mut self.place,
                    _ => &mut self.modules,
                };
                match k {
                    // Escape clears the field first, then leaves it.
                    KeyIn::Escape if buf.is_empty() => self.focus = None,
                    KeyIn::Escape => buf.clear(),
                    k => {
                        if !self.caret.key(buf, &k) {
                            return;
                        }
                    }
                }
                if matches!(f, Focus::Place(_)) {
                    self.place_due = Some(Instant::now() + DEBOUNCE);
                }
            }
            None if k == KeyIn::Escape => p.close = true,
            None => {}
        }
    }

    fn paint(&mut self, ui: &mut Ui, r: [f32; 4], s: &mut Settings, data: &Data, p: &mut Pending, lang: Lang) {
        self.zone = None;
        self.refocused = false;
        self.hot.clear();
        let c = Ctx { lang, data };
        if self.night.is_none() {
            // Opened on the theme that shows now.
            self.night = Some(appearance::night_now(s).unwrap_or(false));
            self.old_open = self.theme_now(s).starts_with("old-");
        }
        let two = s.auto_theme.clone();
        self.k.window(ui, r, RADIUS);
        // Under an open menu or question nothing answers.
        ui.enabled = !self.modal();
        self.sidebar(ui, r, s, p, lang);
        self.pane(ui, r, s, &c, p);
        if !std::mem::replace(&mut ui.enabled, true) {
            self.over(ui, r, s, p, lang);
        }
        if s.auto_theme != two {
            self.night = Some(appearance::night_now(s).unwrap_or(false));
        }
        // A press outside the focused control commits its edit and leaves it.
        if let Some((x, y, _)) = ui.input.press {
            if !self.refocused && self.focus.is_some() && !self.zone.is_some_and(|z| inside(z, (x, y))) {
                self.blur(s, p);
            }
        }
        if self.place_due.is_some_and(|d| Instant::now() >= d) {
            self.place_due = None;
            self.search_place(p, lang);
        }
    }

    /// The settings under the search field's words, or the pages.
    fn sidebar(&mut self, ui: &mut Ui, r: [f32; 4], s: &mut Settings, p: &mut Pending, lang: Lang) {
        let k = self.k;
        let (x, w) = (r[0] + 12.0, SIDE - 22.0);
        let cy = r[1] + 32.0;
        skin::mark(ui, [x + 6.0, cy - 16.0, 32.0, 32.0]);
        let v = format!("v{}", env!("CARGO_PKG_VERSION"));
        let vw = ui.measure(&v, 11.5, 400);
        ui.label("Airybar", 17.0, 650, x + 47.0, w - 53.0 - vw, cy, Align::Start, k.ink);
        ui.label(&v, 11.5, 400, x + w - 6.0 - vw, vw + 1.0, cy, Align::Start, k.muted);
        self.grip = [x, r[1], w, 58.0];
        let f = [x, r[1] + 61.0, w, FIELD_H];
        let focused = self.focus == Some(Focus::Search);
        let face = Quad::new(f[0], f[1], f[2], f[3], if focused { k.sheet } else { k.well }).radius(10.0);
        ui.quad(if focused { face.border(1.0, k.link) } else { face });
        skin::icon(ui, "search", x + 18.0, f[1] + FIELD_H / 2.0, 16.0, k.icon);
        ui.edit_line([x + 33.0, f[1], w - 43.0, FIELD_H], &self.query, tr(lang, "settings.search"), focused.then_some(&mut self.caret), 13.0);
        self.hot.push(f);
        if focused {
            self.zone = Some(f);
        }
        ui.name(tr(lang, "settings.search"));
        ui.field();
        if ui.clicked(f) {
            self.focus_on(Focus::Search, String::new(), s, p);
        }
        let foot = self.look_switch(ui, r, s, p, lang);
        let top = f[1] + FIELD_H + 12.0;
        let area = [x - 2.0, top, w + 6.0, foot - 8.0 - top];
        let row = |y: f32, h: f32| [x, y, w, h];
        if !self.query.trim().is_empty() {
            const HIT: f32 = 48.0;
            let hits = search(lang, &self.query);
            if hits.is_empty() {
                ui.label(bi(lang, "", "No matching settings"), 13.0, 400, x, w, top + 24.0, Align::Center, k.muted);
            }
            let mut go = None;
            self.hot.push([area[0], top, area[2], area[3].min(hits.len() as f32 * HIT)]);
            listing(ui, RESULTS, area, hits.len() as f32 * HIT, |ui, off| {
                for (n, &i) in hits.iter().enumerate() {
                    let b = row(top + n as f32 * HIT - off, HIT - 2.0);
                    k.nav_row(ui, b, false);
                    ui.label(tab_label(lang, table().rows[i].tab), 11.5, 400, x + 11.0, w - 22.0, b[1] + 32.0, Align::Start, k.muted);
                    ui.label(&row_title(lang, i), 13.0, 500, x + 11.0, w - 22.0, b[1] + 15.0, Align::Start, k.ink);
                    if ui.clicked(b) {
                        go = Some(i);
                    }
                }
            });
            if let Some(i) = go {
                self.go(i, lang);
            }
            return;
        }
        const ROW: f32 = 38.0;
        const RULE: f32 = 15.0;
        let content = NAV.iter().map(|g| g.len() as f32 * ROW).sum::<f32>() + RULE * (NAV.len() - 1) as f32;
        self.hot.push([area[0], top, area[2], area[3].min(content)]);
        let mut pick = None;
        listing(ui, NAV_LIST, area, content, |ui, off| {
            let mut y = top - off;
            for (g, tabs) in NAV.iter().enumerate() {
                if g > 0 {
                    ui.quad(Quad::new(x + 11.0, y + 6.0, w - 22.0, 1.0, k.edge(0.12)));
                    y += RULE;
                }
                for &tab in tabs.iter() {
                    let b = row(y, ROW - 2.0);
                    let on = tab == self.tab;
                    k.nav_row(ui, b, on);
                    let cy = y + (ROW - 2.0) / 2.0;
                    skin::icon(ui, tab.icon(), x + 20.0, cy, 18.0, if on { k.link } else { k.icon });
                    ui.label(tab_label(lang, tab), 13.0, if on { 600 } else { 500 }, x + 40.0, w - 48.0, cy, Align::Start, k.ink);
                    ui.choice(on);
                    if ui.clicked(b) {
                        pick = Some(tab);
                    }
                    y += ROW;
                }
            }
        });
        if let Some(tab) = pick {
            self.tab = tab;
        }
    }

    /// Light, dark or Windows' own mode for this window, at the foot of the sidebar. Where it starts.
    fn look_switch(&mut self, ui: &mut Ui, r: [f32; 4], s: &mut Settings, p: &mut Pending, lang: Lang) -> f32 {
        let k = self.k;
        const B: f32 = 32.0;
        let looks = [("light", "sun", bi(lang, "", "Light")), ("dark", "moon", bi(lang, "", "Dark")), ("auto", "monitor", bi(lang, "", "Follow Windows"))];
        let (w, h) = (3.0 * B + 10.0, skin::SEG_H + 6.0);
        let (x, y) = (r[0] + SIDE - 14.0 - w, r[1] + r[3] - 12.0 - h);
        ui.quad(Quad::new(x, y, w, h, k.well).radius(11.0));
        self.hot.push([x, y, w, h]);
        let mut said = bi(lang, "", "Window");
        for (i, (id, icon, name)) in looks.into_iter().enumerate() {
            let b = [x + 3.0 + i as f32 * (B + 2.0), y + 3.0, B, skin::SEG_H];
            let on = s.settings_look == id;
            if on {
                k.thumb(ui, b);
            }
            let hover = ui.hovered(b);
            if hover {
                // Three bare icons: the one under the pointer says what it is.
                said = if id == "auto" { bi(lang, "", "System") } else { name };
            }
            skin::icon(ui, icon, b[0] + B / 2.0, b[1] + skin::SEG_H / 2.0, 16.0, if on || hover { k.ink } else { k.muted });
            ui.name(name);
            ui.choice(on);
            if ui.clicked(b) && !on {
                s.settings_look = id.into();
                p.changed = true;
            }
        }
        ui.label(said, 12.5, 400, r[0] + 20.0, x - r[0] - 26.0, y + h / 2.0, Align::Start, k.muted);
        y
    }

    fn sec_desc(&self, sec: &Sec, s: &Settings, lang: Lang) -> Option<String> {
        let d = sec.desc?;
        Some(if d == "modules.desc" {
            let total = picker::CATALOG.len();
            let on = picker::CATALOG.iter().filter(|m| !s.disabled_modules.iter().any(|x| x == m.id)).count();
            ui_fill(lang, d, &[("on", &on.to_string()), ("total", &total.to_string())])
        } else {
            tr(lang, d).to_string()
        })
    }

    /// The line under a setting's label; true when it is about how things are now.
    fn hint(&self, row: &Row, lang: Lang) -> Option<(String, bool)> {
        if row.bare {
            return None;
        }
        if matches!(row.label, Label::Key("settings.searchHotkey")) && lucent_core::win32::sentinel::search_hotkey_status() == "taken" {
            return Some((tr(lang, "settings.searchHotkeyTaken").to_string(), true));
        }
        if matches!(row.label, Label::Key("sysmenu.bulge" | "settings.iconMagnify")) && crate::motion::reduced() {
            return Some((bi(lang, "", "Paused: Windows' animation effects are off").to_string(), true));
        }
        if matches!(row.label, Label::TrayFlyout(0)) {
            return Some((tray_flyout_text(lang, 2).to_string(), false));
        }
        row.hint.map(|h| (tr(lang, h).to_string(), false))
    }

    fn place_results(&self, c: &Ctx) -> (Vec<(String, String, Place)>, bool) {
        let q = self.place.trim();
        if q.chars().count() < 2 {
            return (Vec::new(), false);
        }
        let v = c.data.get("geocode");
        if text(v, "target") != "weather" || text(v, "query") != q {
            return (Vec::new(), false);
        }
        let found = list(v, "places")
            .iter()
            .map(|pl| {
                let sub = [text(pl, "admin"), text(pl, "country")].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(", ");
                let place = Place::City { name: text(pl, "name").into(), lat: num(pl, "latitude").unwrap_or(0.0), lon: num(pl, "longitude").unwrap_or(0.0) };
                (text(pl, "name").to_string(), sub, place)
            })
            .collect();
        (found, !v["error"].is_null())
    }

    fn search_place(&self, p: &mut Pending, lang: Lang) {
        let Some(Focus::Place(_)) = self.focus else { return };
        let q = self.place.trim().to_string();
        if q.chars().count() < 2 {
            return;
        }
        p.acts.push(Act::Geocode("weather", q, lang.code()));
    }

    /// The theme these pages edit: of day or night once each has its own, else the bar's. One screen's own bar has one
    /// theme.
    fn theme_now<'a>(&self, s: &'a Settings) -> &'a str {
        self.slot(s).map_or(&s.theme, |night| day_or_night(s, night))
    }

    /// Whether the night's theme is the one being edited (None: day and night have the same).
    fn slot(&self, s: &Settings) -> Option<bool> {
        (s.auto_theme != "off" && self.target == 0).then_some(self.night.unwrap_or(false))
    }

    fn set_theme(&self, s: &mut Settings, v: &str) {
        match self.slot(s) {
            Some(true) => s.night_theme = v.into(),
            Some(false) => s.day_theme = v.into(),
            None => s.theme = v.into(),
        }
    }

    fn style_now(&self, s: &Settings) -> Option<&'static str> {
        style_of(&Settings { theme: self.theme_now(s).into(), ..s.clone() })
    }

    fn set_style(&self, s: &mut Settings, id: &str) {
        let shown = s.theme.clone();
        apply_style(s, id);
        let theme = std::mem::replace(&mut s.theme, shown);
        self.set_theme(s, &theme);
    }

    /// The control's own size, in at most `w`.
    fn natural(&mut self, ui: &mut Ui, row: &Row, w: f32, s: &Settings, c: &Ctx) -> (f32, f32) {
        let (lang, k) = (c.lang, self.k);
        match row.ctl {
            Ctl::Toggle(..) => (skin::SWITCH[0], skin::SWITCH[1]),
            Ctl::Slider { .. } => (SLIDER_W, 24.0),
            Ctl::Text(_, tw) => (tw, FIELD_H),
            Ctl::Pair(_, _, [a, b]) => (a + 8.0 + b, FIELD_H),
            Ctl::Seg { values, name, .. } => {
                let labels: Vec<String> = values.iter().map(|v| name(lang, v)).collect();
                k.seg_layout(ui, &labels, w, false).1
            }
            Ctl::Dots { values, .. } => {
                let auto = if values.contains(&"") { self.auto_w(ui, lang) - DOT } else { 0.0 };
                (values.len() as f32 * (DOT + 9.0) - 9.0 + auto, DOT)
            }
            Ctl::Actions(list) => {
                let labels: Vec<String> = list.iter().map(|(l, _)| l.text(lang)).collect();
                button_layout(ui, &labels, w).1
            }
            Ctl::Info(f, btn) => {
                let bw = btn.map_or(0.0, |(l, _)| button_w(ui, &l.text(lang)) + 10.0);
                let tw = ui.measure(&f(c), 13.0, 400).ceil() + 1.0;
                ((tw + bw).min(w), if btn.is_some() { FIELD_H } else { 20.0 })
            }
            Ctl::Keys(keys) => (keys.iter().map(|l| ui.measure(&l.text(lang), 13.0, 500).ceil() + 18.0 + 8.0).sum::<f32>() - 8.0, 26.0),
            Ctl::Custom(custom) => self.custom_size(ui, custom, w, s, c),
        }
    }

    /// The « Auto » pill of a row of colours.
    fn auto_w(&self, ui: &mut Ui, lang: Lang) -> f32 {
        ui.measure(tr(lang, "settings.timeAuto"), 12.0, 500).ceil() + 20.0
    }

    fn custom_size(&mut self, ui: &mut Ui, custom: Custom, w: f32, s: &Settings, c: &Ctx) -> (f32, f32) {
        let lang = c.lang;
        match custom {
            Custom::Screens => {
                if !s.bars_per_screen || self.screens < 2 {
                    return (0.0, 0.0);
                }
                let labels = self.screen_labels(lang);
                self.k.seg_layout(ui, &labels, w, false).1
            }
            Custom::Stage => (w, STAGE_H + 12.0),
            Custom::Themes => (w, GLASS_CELL + 8.0 + grid_h(THEMES.len() - GLASSES, cols(ui, &theme_names(lang, &THEMES[GLASSES..]), w, 10))),
            Custom::OldThemes => (w, 30.0 + if self.old_open { grid_h(OLD_THEMES.len(), cols(ui, &theme_names(lang, &OLD_THEMES), w, 10)) + 4.0 } else { 0.0 }),
            Custom::GlassStyle => {
                let labels = style_labels(lang);
                (w, self.k.seg_layout(ui, &labels, w, true).1.1)
            }
            Custom::Tints => (w, grid_h(TINTS.len(), cols(ui, &tint_names(lang), w, 8))),
            Custom::Font => (178.0, FIELD_H),
            Custom::TraySize => (28.0 + 8.0 + SLIDER_W + 8.0 + 28.0, 28.0),
            Custom::SaveRecipe => (200.0 + 8.0 + button_w(ui, bi(lang, "", "Save")), FIELD_H + if self.preset_error { 22.0 } else { 0.0 }),
            Custom::Presets => (w, self.presets.len() as f32 * 42.0),
            Custom::Recipes => (w, self.recipe_h(ui, w, lang).0),
            Custom::Modules => {
                let groups = self.module_groups(lang);
                let h: f32 = groups.iter().map(|(_, m)| 34.0 + m.len().div_ceil(2) as f32 * 40.0).sum();
                (w, FIELD_H + if groups.is_empty() { 40.0 } else { h })
            }
            Custom::Weather => {
                let mut h = FIELD_H;
                if self.focus == Some(Focus::Place(custom)) {
                    let (found, error) = self.place_results(c);
                    h += found.len().min(5) as f32 * 34.0 + if found.is_empty() { 0.0 } else { 6.0 } + if error { 24.0 } else { 0.0 };
                }
                (300.0, h)
            }
            Custom::About => (w, 132.0),
        }
    }

    fn screen_labels(&self, lang: Lang) -> Vec<String> {
        std::iter::once(screens_text(lang, 2).to_string()).chain((1..=self.screens).map(|n| format!("{} {n}", screens_text(lang, 3)))).collect()
    }

    /// The modules the filter lets through, by category.
    fn module_groups(&self, lang: Lang) -> Vec<(&'static str, Vec<&'static picker::Def>)> {
        let found = picker::search(&self.modules, None, lang, &[]);
        picker::CATEGORIES
            .iter()
            .map(|c| (picker::category(lang, c), found.iter().filter(|d| d.category == *c).copied().collect::<Vec<_>>()))
            .filter(|(_, m)| !m.is_empty())
            .collect()
    }

    /// The height of the recipe cards in `w`, and the lines their descriptions take.
    fn recipe_h(&mut self, ui: &mut Ui, w: f32, lang: Lang) -> (f32, usize) {
        let tw = (w - 24.0) / 3.0 - 26.0;
        let lines = RECIPES.iter().map(|r| self.wrap_text(ui, &r.desc(lang), 12.0, tw).len()).max().unwrap_or(1);
        (148.0 + lines as f32 * 18.0, lines)
    }

    /// Where the parts of a row go in the `w` it has.
    fn geo(&mut self, ui: &mut Ui, row: &Row, w: f32, s: &Settings, c: &Ctx) -> Geo {
        if row.bare {
            let ctl = self.natural(ui, row, w, s, c);
            // Nothing to show (no recipe of one's own yet): no room for it.
            return Geo { h: if ctl.1 > 0.0 { ctl.1 + 12.0 } else { 0.0 }, below: true, ctl, label_w: w };
        }
        let w = if row.sub { w - SUB } else { w };
        let mut ctl = self.natural(ui, row, w, s, c);
        if ctl.1 <= 0.0 {
            return Geo { h: 0.0, below: false, ctl, label_w: w };
        }
        let below = row.full || ctl.0 > w - if row.half { 70.0 } else { 170.0 };
        let label_w = if below { w } else { w - ctl.0 - 24.0 };
        let hint = match self.hint(row, c.lang) {
            Some((h, _)) => self.wrap_text(ui, &h, 12.0, label_w.min(HINT_W)).len(),
            None => 0,
        };
        let text = 20.0 + hint as f32 * 18.0;
        if below {
            // Under its label a slider has the whole line.
            if matches!(row.ctl, Ctl::Slider { .. }) || matches!(row.ctl, Ctl::Custom(Custom::TraySize)) {
                ctl.0 = ctl.0.max(w.min(460.0));
            }
            ctl.0 = ctl.0.min(w);
            return Geo { h: 8.0 + text + 9.0 + ctl.1 + 8.0, below, ctl, label_w };
        }
        Geo { h: (text.max(ctl.1) + 16.0).max(if row.half { 40.0 } else { 46.0 }), below, ctl, label_w }
    }

    fn pane(&mut self, ui: &mut Ui, r: [f32; 4], s: &mut Settings, c: &Ctx, p: &mut Pending) {
        let (lang, k) = (c.lang, self.k);
        let sheet = [r[0] + SIDE, r[1] + EDGE, r[2] - SIDE - EDGE, r[3] - 2.0 * EDGE];
        k.raised(ui, sheet, 16.0, k.sheet, 3.0, 8.0);
        let (x, w) = (sheet[0] + INSET, sheet[2] - 2.0 * INSET);
        self.header(ui, sheet, s, p, lang);
        let tb = table();
        let tab = self.tab;
        // Sizes first: the tabs and the scroll thumb need them.
        let secs: Vec<usize> = (0..tb.secs.len()).filter(|&i| tb.secs[i].tab == tab).collect();
        let named = secs.len() > 1;
        let mut blocks: Vec<Block> = Vec::with_capacity(secs.len());
        let mut y = 0.0;
        for (n, &si) in secs.iter().enumerate() {
            let sec = &tb.secs[si];
            let top = y;
            y += if n > 0 { 33.0 } else { 22.0 };
            // The pictures of the themes say what they are; a page of one section has its own title.
            let title = named && !(n == 0 && tab == Tab::Appearance);
            let title_y = y;
            if title {
                y += 24.0;
            }
            let desc = self.sec_desc(sec, s, lang).map(|d| self.wrap_text(ui, &d, 13.0, w.min(HINT_W + 60.0))).unwrap_or_default();
            y += desc.len() as f32 * 19.0 + if desc.is_empty() { 0.0 } else { 6.0 };
            let mut rows: Vec<(usize, Geo, [f32; 4])> = Vec::new();
            let mut left_open = None;
            for (i, row) in tb.rows.iter().enumerate().filter(|(_, x)| x.sec == si) {
                if !(row.show)(s) {
                    continue;
                }
                let cell = if row.half { (w - GAP) / 2.0 } else { w };
                let g = self.geo(ui, row, cell, s, c);
                match left_open.take().filter(|_| row.half) {
                    // The second of two on a line.
                    Some(at) => rows.push((i, g, [cell + GAP, at, cell, g.h])),
                    None => {
                        rows.push((i, g, [0.0, y, cell, g.h]));
                        left_open = row.half.then_some(y);
                        y += g.h;
                    }
                }
            }
            y += 6.0 + if n + 1 < secs.len() { 10.0 } else { 0.0 };
            blocks.push(Block { sec: si, top, title: title.then_some(title_y), desc, rows });
        }
        let content = y + 34.0;
        let id = ui.id(PANE);
        if self.shown_tab != Some(tab) {
            self.shown_tab = Some(tab);
            self.section = None;
            ui.input.scroll.remove(&id);
        }
        let head = sheet[1] + if named { 90.0 } else { 56.0 };
        let area = [sheet[0], head, sheet[2] - 3.0, sheet[1] + sheet[3] - head];
        let max = (content - area[3]).max(0.0);
        if named {
            self.sections(ui, [sheet[0], sheet[1] + 55.0, sheet[2], 34.0], &blocks, max, lang);
        }
        ui.quad(Quad::new(sheet[0], head - 1.0, sheet[2], 1.0, k.line));
        // The scroll thumb's strip.
        self.hot.push([area[0] + area[2] - 12.0, area[1], 12.0, area[3]]);
        let mut cards = Vec::new();
        listing(ui, PANE, area, content, |ui, off| {
            let at = |y: f32| area[1] + y - off;
            for (n, b) in blocks.iter().enumerate() {
                if n > 0 {
                    ui.quad(Quad::new(x, at(b.top), w, 1.0, k.line));
                }
                let mut y = b.title.map_or(b.top + 22.0, |t| {
                    ui.label(&tb.secs[b.sec].title.text(lang), 15.0, 650, x, w, at(t) + 11.0, Align::Start, k.ink);
                    t + 24.0
                });
                for l in &b.desc {
                    ui.label(l, 13.0, 400, x, w, at(y) + 9.5, Align::Start, k.muted);
                    y += 19.0;
                }
                for &(i, g, rect) in &b.rows {
                    if g.h <= 0.0 {
                        continue;
                    }
                    let rect = [x + rect[0], at(rect[1]), rect[2], rect[3]];
                    if self.jump == Some(i) {
                        self.jump = None;
                        self.flash = Some((i, Instant::now()));
                        self.section = None;
                        ui.input.scroll.insert(id, (rect[1] + off - area[1] - 60.0).clamp(0.0, max));
                        ui.moving = true;
                    }
                    if self.flash.is_some_and(|(f, at)| f == i && at.elapsed() < FLASH) {
                        ui.quad(Quad::new(rect[0] - 9.0, rect[1] - 1.0, rect[2] + 18.0, rect[3] + 2.0, [0.0; 4]).radius(13.0).border(2.0, k.accent));
                    }
                    // Rows out of view still count as the keyboard's stops; what they paint is cut off.
                    self.row(ui, i, &tb.rows[i], g, rect, s, c, p);
                    let (top, bottom) = (rect[1].max(area[1]), (rect[1] + rect[3]).min(area[1] + area[3]));
                    if bottom > top {
                        cards.push([rect[0], top, rect[2], bottom - top]);
                    }
                }
            }
        });
        self.hot.extend(cards);
        // A jump to a row its page hides (a switch it depends on is off) lands on the page.
        self.jump = None;
        if self.flash.is_some_and(|(_, at)| at.elapsed() >= FLASH) {
            self.flash = None;
        }
    }

    /// The page's name, « Always on top » and the close button.
    fn header(&mut self, ui: &mut Ui, sheet: [f32; 4], s: &mut Settings, p: &mut Pending, lang: Lang) {
        let k = self.k;
        let cy = sheet[1] + 31.0;
        let close = [sheet[0] + sheet[2] - 46.0, cy - 15.0, 30.0, 30.0];
        let pin = tr(lang, "settings.alwaysOnTop");
        let pw = ui.measure(pin, 12.5, 500).ceil() + 41.0;
        let chip = [close[0] - 8.0 - pw, cy - 15.0, pw, 30.0];
        let tx = sheet[0] + INSET;
        ui.label(tab_label(lang, self.tab), 22.0, 650, tx, chip[0] - tx - 12.0, cy, Align::Start, k.ink);
        let on = s.settings_always_on_top;
        let hover = ui.hovered(chip);
        let ink = if on { k.on_go } else if hover { k.ink } else { k.muted };
        if on || hover {
            ui.quad(Quad::new(chip[0], chip[1], chip[2], chip[3], if on { k.go } else { k.ctl }).radius(15.0));
        }
        skin::icon(ui, "pin", chip[0] + 16.5, cy, 15.0, ink);
        ui.label(pin, 12.5, 500, chip[0] + 30.0, pw - 38.0, cy, Align::Start, ink);
        self.hot.extend([chip, close]);
        ui.choice(on);
        if ui.clicked(chip) {
            s.settings_always_on_top = !on;
            p.changed = true;
        }
        if k.round(ui, close, bi(lang, "", "Close"), "x", 16.0, false) {
            p.close = true;
        }
    }

    /// The page's sections as tabs: a click scrolls to one, scrolling moves the mark.
    fn sections(&mut self, ui: &mut Ui, r: [f32; 4], blocks: &[Block], max: f32, lang: Lang) {
        let k = self.k;
        let id = ui.id(PANE);
        let to = ui.input.scroll.get(&id).copied().unwrap_or(0.0);
        // The last sections may be too short to reach the top: a click still marks the one it was on.
        let clicked = self.section.filter(|&(_, at)| (at - to).abs() < 0.5).map(|(n, _)| n);
        let on = clicked.unwrap_or_else(|| if max > 0.0 && to >= max - 1.0 { blocks.len() - 1 } else { blocks.iter().rposition(|b| b.top <= to + 60.0).unwrap_or(0) });
        let names: Vec<String> = blocks.iter().map(|b| table().secs[b.sec].title.text(lang)).collect();
        let widths: Vec<f32> = names.iter().map(|n| ui.measure(n, 13.0, 600).ceil() + 18.0).collect();
        let total = widths.iter().sum::<f32>() + 4.0 * (widths.len() - 1) as f32;
        let area = [r[0] + 17.0, r[1], r[2] - 34.0, r[3]];
        // More than fit: the marked one stays in the middle.
        let before = widths[..on].iter().sum::<f32>() + 4.0 * on as f32;
        let shift = (before + widths[on] / 2.0 - area[2] / 2.0).clamp(0.0, (total - area[2]).max(0.0));
        self.hot.push([area[0], area[1], total.min(area[2]), area[3]]);
        let mut pick = None;
        ui.clipped(area, |ui| {
            let mut x = area[0] - shift;
            for (n, (name, w)) in names.iter().zip(&widths).enumerate() {
                let b = [x, r[1], *w, r[3]];
                let ink = if n == on || ui.hovered(b) { k.ink } else { k.muted };
                ui.label(name, 13.0, if n == on { 600 } else { 500 }, x, *w, r[1] + 17.0, Align::Center, ink);
                if n == on {
                    ui.quad(Quad::new(x + 9.0, r[1] + r[3] - 3.0, w - 18.0, 3.0, k.accent).radius(1.5));
                }
                ui.choice(n == on);
                // Cut off at the strip's end: only what shows can be clicked.
                if ui.clicked(b) && (ui.input.kb_activate || inside(area, ui.input.cursor)) {
                    pick = Some(n);
                }
                x += w + 4.0;
            }
        });
        if let Some(n) = pick {
            let at = blocks[n].top.min(max);
            self.section = Some((n, at));
            ui.scroll_to(PANE, at);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn row(&mut self, ui: &mut Ui, i: usize, row: &Row, g: Geo, rect: [f32; 4], s: &mut Settings, c: &Ctx, p: &mut Pending) {
        let (lang, k) = (c.lang, self.k);
        let title = row.label.text(lang);
        if row.bare {
            ui.name(&title);
            return self.control(ui, i, row, [rect[0], rect[1] + 4.0, rect[2], g.ctl.1], s, c, p);
        }
        let mut inner = rect;
        if row.sub {
            ui.quad(Quad::new(rect[0] + 4.0, rect[1] + 8.0, 2.0, rect[3] - 16.0, k.line).radius(1.0));
            inner = [rect[0] + SUB, rect[1], rect[2] - SUB, rect[3]];
        }
        let hint = self.hint(row, lang);
        let lines = hint.as_ref().map(|(h, _)| self.wrap_text(ui, h, 12.0, g.label_w.min(HINT_W))).unwrap_or_default();
        let th = 20.0 + lines.len() as f32 * 18.0;
        // A control that opened under itself (the cities found) leaves its label on the first line.
        let open = matches!(row.ctl, Ctl::Custom(Custom::Weather | Custom::SaveRecipe));
        let top = if g.below { rect[1] + 8.0 } else if open { rect[1] + 14.0 } else { rect[1] + (rect[3] - th) / 2.0 };
        ui.label(&title, 13.5, 500, inner[0], g.label_w, top + 10.0, Align::Start, k.ink);
        let color = if hint.as_ref().is_some_and(|(_, now)| *now) { k.link } else { k.muted };
        for (n, l) in lines.iter().enumerate() {
            ui.label(l, 12.0, 400, inner[0], g.label_w, top + 29.0 + n as f32 * 18.0, Align::Start, color);
        }
        let ctl = if g.below {
            [inner[0], rect[1] + rect[3] - 8.0 - g.ctl.1, g.ctl.0, g.ctl.1]
        } else {
            [inner[0] + inner[2] - g.ctl.0, rect[1] + (rect[3] - g.ctl.1) / 2.0, g.ctl.0, g.ctl.1]
        };
        // The control is called by its label, not by the hint's last line.
        ui.name(&title);
        self.control(ui, i, row, ctl, s, c, p);
    }

    #[allow(clippy::too_many_arguments)]
    fn control(&mut self, ui: &mut Ui, i: usize, row: &Row, r: [f32; 4], s: &mut Settings, c: &Ctx, p: &mut Pending) {
        let (lang, k) = (c.lang, self.k);
        let cy = r[1] + r[3] / 2.0;
        match row.ctl {
            Ctl::Toggle(get, set) => {
                let on = get(s);
                if k.switch(ui, i as u64 + 1, r[0], cy, on) {
                    set(s, !on);
                    p.changed = true;
                }
            }
            Ctl::Seg { values, get, set, name } => {
                let cur = get(s);
                let labels: Vec<String> = values.iter().map(|v| name(lang, v)).collect();
                if let Some(n) = k.seg(ui, (r[0], r[1]), r[2] + 0.5, &labels, values.iter().position(|v| *v == cur), false) {
                    if values[n] != cur {
                        set(s, values[n]);
                        p.changed = true;
                    }
                }
            }
            Ctl::Dots { values, get, set } => {
                let cur = get(s);
                let mut x = r[0];
                for v in values {
                    let on = *v == cur;
                    let w = if v.is_empty() { self.auto_w(ui, lang) } else { DOT };
                    let b = [x, r[1], w, DOT];
                    match theme::hex(v) {
                        Some(color) => ui.quad(Quad::new(b[0], b[1], w, DOT, color).radius(DOT / 2.0).border(1.0, k.edge(0.18))),
                        None => {
                            ui.quad(Quad::new(b[0], b[1], w, DOT, k.ctl).radius(DOT / 2.0));
                            ui.label(tr(lang, "settings.timeAuto"), 12.0, 500, x, w, cy, Align::Center, k.ink);
                        }
                    }
                    if on {
                        k.ring(ui, b, DOT / 2.0);
                    }
                    if !v.is_empty() {
                        ui.name(&format!("{} {v}", row.label.text(lang)));
                    }
                    ui.choice(on);
                    if ui.clicked(b) && !on {
                        set(s, v);
                        p.changed = true;
                    }
                    x += w + 9.0;
                }
            }
            Ctl::Slider { get, set, min, max, step, fmt } => {
                let v = get(s);
                let frac = ((v - min) / (max - min)).clamp(0.0, 1.0) as f32;
                let track = [r[0], r[1], r[2] - 62.0, r[3]];
                let rainbow = get as usize == (accent_hue as GetF) as usize;
                if let Some(f) = k.slider(ui, 100 + i as u64, track, frac, (step / (max - min)) as f32, rainbow) {
                    let nv = (((min + f as f64 * (max - min)) / step).round() * step).clamp(min, max);
                    if (nv - v).abs() > 1e-9 {
                        set(s, nv);
                        p.changed = true;
                    }
                }
                ui.label_ltr(&fmt(lang, get(s)), 13.0, 500, r[0] + r[2] - 56.0, 56.0, cy, Align::End, k.ink);
            }
            Ctl::Text(f, _) => self.field(ui, i, 0, f, r, s, p),
            Ctl::Pair(a, b, [aw, bw]) => {
                // Narrower than the two want: both give.
                let z = r[2] / (aw + 8.0 + bw);
                self.field(ui, i, 0, a, [r[0], r[1], aw * z, r[3]], s, p);
                self.field(ui, i, 1, b, [r[0] + (aw + 8.0) * z, r[1], bw * z, r[3]], s, p);
            }
            Ctl::Actions(list) => {
                let labels: Vec<String> = list.iter().map(|(l, _)| l.text(lang)).collect();
                let boxes = button_layout(ui, &labels, r[2] + 0.5).0;
                for ((b, l), (_, cmd)) in boxes.iter().zip(&labels).zip(list) {
                    let face = if *cmd == Cmd::Picker { Face::Go } else { Face::Plain };
                    if k.button(ui, [r[0] + b[0], r[1] + b[1], b[2], b[3]], l, face) {
                        self.run(*cmd, s, p, lang);
                    }
                }
            }
            Ctl::Info(f, btn) => {
                let bw = btn.map_or(0.0, |(l, _)| button_w(ui, &l.text(lang)) + 10.0);
                ui.label(&f(c), 13.0, 400, r[0], r[2] - bw, cy, Align::Start, k.muted);
                if let Some((l, cmd)) = btn {
                    if k.button(ui, [r[0] + r[2] - bw + 10.0, r[1], bw - 10.0, r[3]], &l.text(lang), Face::Plain) {
                        self.run(cmd, s, p, lang);
                    }
                }
            }
            Ctl::Keys(keys) => {
                let mut x = r[0];
                for l in keys {
                    let l = l.text(lang);
                    let w = ui.measure(&l, 13.0, 500).ceil() + 18.0;
                    ui.quad(Quad::new(x, r[1] + 1.0, w, r[3], k.line).radius(7.0));
                    ui.quad(Quad::new(x, r[1], w, r[3] - 1.0, k.ctl).radius(7.0).border(1.0, k.line));
                    ui.label(&l, 13.0, 500, x, w, cy - 0.5, Align::Center, k.ink);
                    x += w + 8.0;
                }
            }
            Ctl::Custom(custom) => self.custom(ui, custom, r, s, c, p),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn field(&mut self, ui: &mut Ui, i: usize, sub: u8, f: Field, r: [f32; 4], s: &mut Settings, p: &mut Pending) {
        let focused = self.focus == Some(Focus::Field(i, sub));
        // While typing, the field scrolls to keep the caret in view.
        let shown = if focused { self.edit.clone() } else { (f.get)(s) };
        let placeholder = ui_dyn(ui.cx.lang, f.placeholder).unwrap_or(f.placeholder);
        if self.entry(ui, r, &shown, placeholder, focused, &row_title(ui.cx.lang, i)) {
            let initial = (f.get)(s);
            self.focus_on(Focus::Field(i, sub), initial, s, p);
        }
    }

    /// A text field that has the keyboard when `focused`; true when it is to get it.
    fn entry(&mut self, ui: &mut Ui, r: [f32; 4], text: &str, placeholder: &str, focused: bool, name: &str) -> bool {
        self.k.field(ui, r, text, placeholder, focused.then_some(&mut self.caret));
        if focused {
            self.zone = Some(r);
        }
        ui.name(name);
        ui.field();
        ui.clicked(r) && !focused
    }

    fn run(&mut self, cmd: Cmd, s: &mut Settings, p: &mut Pending, lang: Lang) {
        match cmd {
            Cmd::Picker => p.cmds.push(Do::Picker),
            Cmd::Wizard => p.cmds.push(Do::Wizard),
            Cmd::Restore => p.cmds.push(Do::RestoreTaskbar),
            Cmd::Quit => p.cmds.push(Do::Quit),
            Cmd::DataFolder => p.acts.push(Act::Open(data_dir())),
            Cmd::ExportLayout => p.cmds.push(Do::ExportLayout(self.hwnd)),
            Cmd::ImportLayout => p.cmds.push(Do::ImportLayout(self.hwnd)),
            Cmd::StartImage => p.acts.push(Act::StartImage(self.hwnd, tr(lang, "startbtn.change").trim_end_matches('…').to_string())),
            Cmd::UseWindowsLogo | Cmd::ResetStartImage => p.changed |= s.use_builtin_start_icon(cmd == Cmd::UseWindowsLogo),
        }
    }

    /// Settings › Widgets › Hidden icons size: − / slider / + in logical px; opens the real flyout on the dock.
    fn tray_size_block(&mut self, ui: &mut Ui, r: [f32; 4], s: &mut Settings, p: &mut Pending) {
        let k = self.k;
        // « Medium » is the card's own default, so it moves with the card's scale, not always with the bar.
        let dock_size = crate::widgets::tray::flyout_size(&theme::size(&s.size), s);
        let (min_px, max_px) = (MIN_TRAY_ICON_SIZE as f32, MAX_TRAY_ICON_SIZE as f32);
        let cur_px = crate::widgets::tray::tray_icon_px(&dock_size, &s.tray_icon_size);
        let b = 28.0;
        let mut next_px = None;
        let lang = ui.cx.lang;
        for (x, id, name, delta) in [(r[0], "minus", bi(lang, "", "Smaller"), -1.0f32), (r[0] + r[2] - b, "plus", bi(lang, "", "Larger"), 1.0)] {
            if k.round(ui, [x, r[1], b, b], name, id, 14.0, true) {
                next_px = Some((cur_px + delta).clamp(min_px, max_px));
            }
        }
        let track = [r[0] + b + 8.0, r[1], r[2] - 2.0 * (b + 8.0) - 62.0, b];
        let frac = ((cur_px - min_px) / (max_px - min_px)).clamp(0.0, 1.0);
        ui.name(bi(lang, "", "Exact size"));
        if let Some(f) = k.slider(ui, 980, track, frac, 1.0 / (max_px - min_px), false) {
            next_px = Some((min_px + f * (max_px - min_px)).round().clamp(min_px, max_px));
        }
        if next_px.is_some() || ui.input.active == Some(ui.id(980)) {
            p.cmds.push(Do::PreviewTray);
        }
        if let Some(px) = next_px.filter(|px| (px - cur_px).abs() >= 0.5) {
            set_tray_icon_px(s, &dock_size, px);
            p.changed = true;
        }
        let live = crate::widgets::tray::tray_icon_px(&dock_size, &s.tray_icon_size);
        ui.label_ltr(&format!("{} px", live.round() as i32), 13.0, 500, track[0] + track[2] + 6.0, 56.0, r[1] + b / 2.0, Align::End, k.ink);
    }

    /// A grid of theme swatches: the one clicked. `sun`, `moon`: which are the day's and the night's.
    fn swatches(&self, ui: &mut Ui, r: [f32; 4], ids: &[&'static str], s: &Settings, lang: Lang) -> Option<&'static str> {
        let k = self.k;
        let cur = self.theme_now(s);
        let two = self.slot(s).is_some();
        let names = theme_names(lang, ids);
        let cols = cols(ui, &names, r[2], 10);
        let mut pick = None;
        for (n, id) in ids.iter().enumerate() {
            let c = grid_cell(r, n, cols);
            let on = *id == cur;
            if k.cell(ui, c, &names[n], on) && !on {
                pick = Some(*id);
            }
            let q = [c[0] + (c[2] - SWATCH[0]) / 2.0, c[1] + 7.0, SWATCH[0], SWATCH[1]];
            skin::swatch(ui, &k, id, q, 10.0);
            if on {
                k.ring(ui, q, 10.0);
            }
            if two {
                self.badges(ui, s, id, q[0] + q[2] - 8.0, q[1] - 7.0);
            }
        }
        pick
    }

    fn badges(&self, ui: &mut Ui, s: &Settings, id: &str, x: f32, y: f32) {
        let day = day_or_night(s, false) == id;
        if day {
            self.k.badge(ui, x, y, "sun");
        }
        if day_or_night(s, true) == id {
            self.k.badge(ui, x, if day { y + 20.0 } else { y }, "moon");
        }
    }

    fn custom(&mut self, ui: &mut Ui, custom: Custom, r: [f32; 4], s: &mut Settings, c: &Ctx, p: &mut Pending) {
        let (lang, k) = (c.lang, self.k);
        match custom {
            Custom::Screens => {
                let labels = self.screen_labels(lang);
                if let Some(i) = k.seg(ui, (r[0], r[1]), r[2] + 0.5, &labels, Some(self.target), false) {
                    p.cmds.push(Do::Target(i));
                }
            }
            Custom::Stage => {
                let Some(night) = self.slot(s) else {
                    // One theme: under the sky of the window's own look.
                    skin::sky(ui, [r[0], r[1], r[2], STAGE_H], lang, s, &s.theme, k.dark, None, &theme_name(lang, &s.theme));
                    return;
                };
                let w = (r[2] - 10.0) / 2.0;
                for (n, name) in [(false, bi(lang, "", "Day")), (true, bi(lang, "", "Night"))] {
                    let b = [r[0] + if n { w + 10.0 } else { 0.0 }, r[1], w, STAGE_H];
                    let id = day_or_night(s, n);
                    skin::sky(ui, b, lang, s, id, n, Some(name), &theme_name(lang, id));
                    if n == night {
                        k.ring(ui, b, 16.0);
                    }
                    ui.name(&format!("{name}, {}", theme_name(lang, id)));
                    ui.choice(n == night);
                    if ui.clicked(b) {
                        self.night = Some(n);
                    }
                }
            }
            Custom::Themes => {
                let cur = self.theme_now(s).to_string();
                let two = self.slot(s).is_some();
                let w = (r[2] - 12.0) / 3.0;
                let mut pick = None;
                for (n, id) in THEMES[..GLASSES].iter().enumerate() {
                    let cell = [r[0] + n as f32 * (w + 6.0), r[1], w, GLASS_CELL];
                    let on = cur == *id;
                    if k.cell(ui, cell, &theme_name(lang, id), on) && !on {
                        pick = Some(*id);
                    }
                    let q = [cell[0] + 2.0, cell[1] + 7.0, w - 4.0, 38.0];
                    skin::swatch(ui, &k, id, q, 12.0);
                    if on {
                        k.ring(ui, q, 12.0);
                    }
                    if two {
                        self.badges(ui, s, id, q[0] + q[2] - 13.0, q[1] - 5.0);
                    }
                }
                let below = [r[0], r[1] + GLASS_CELL + 8.0, r[2], r[3] - GLASS_CELL - 8.0];
                if let Some(id) = pick.or(self.swatches(ui, below, &THEMES[GLASSES..], s, lang)) {
                    self.set_theme(s, id);
                    p.changed = true;
                }
            }
            Custom::OldThemes => {
                let title = tr(lang, "settings.oldThemes");
                let tw = ui.measure(title, 13.0, 500).ceil();
                let hint = tr(lang, "settings.oldThemesHint");
                let hw = ui.measure(hint, 12.0, 400).ceil();
                let b = [r[0], r[1], (29.0 + tw + hw).min(r[2]), 30.0];
                let ink = if ui.hovered(b) { k.ink } else { k.muted };
                let cy = r[1] + 15.0;
                skin::icon(ui, if self.old_open { "chevron-up" } else { "chevron-down" }, r[0] + 7.5, cy, 15.0, ink);
                ui.label(hint, 12.0, 400, r[0] + 29.0 + tw, (r[2] - 29.0 - tw).min(hw + 1.0), cy, Align::Start, ink);
                ui.label(title, 13.0, 500, r[0] + 21.0, tw + 1.0, cy, Align::Start, ink);
                if ui.clicked(b) {
                    self.old_open = !self.old_open;
                    ui.moving = true;
                }
                // Folded a frame ago it had no room yet.
                if self.old_open && r[3] > 40.0 {
                    if let Some(id) = self.swatches(ui, [r[0], r[1] + 34.0, r[2], r[3] - 34.0], &OLD_THEMES, s, lang) {
                        self.set_theme(s, id);
                        p.changed = true;
                    }
                }
            }
            Custom::GlassStyle => {
                let now = self.style_now(s);
                if let Some(n) = k.seg(ui, (r[0], r[1]), r[2], &style_labels(lang), STYLE_IDS.iter().position(|v| Some(*v) == now), true) {
                    if now != Some(STYLE_IDS[n]) {
                        self.set_style(s, STYLE_IDS[n]);
                        p.changed = true;
                    }
                }
            }
            Custom::Tints => {
                let names = tint_names(lang);
                let cols = cols(ui, &names, r[2], 8);
                for (n, id) in TINTS.iter().enumerate() {
                    let cell = grid_cell(r, n, cols);
                    let on = s.glass_tint == *id;
                    if k.cell(ui, cell, &names[n], on) && !on {
                        s.glass_tint = (*id).into();
                        p.changed = true;
                    }
                    let q = [cell[0] + (cell[2] - SWATCH[0]) / 2.0, cell[1] + 7.0, SWATCH[0], SWATCH[1]];
                    skin::tint(ui, &k, id, q, 10.0);
                    if on {
                        k.ring(ui, q, 10.0);
                    }
                }
            }
            Custom::Font => {
                let hover = ui.hovered(r);
                ui.quad(Quad::new(r[0], r[1], r[2], r[3], if hover { k.ctl_hover } else { k.ctl }).radius(10.0));
                let cy = r[1] + r[3] / 2.0;
                ui.label(&s.font, 13.0, 500, r[0] + 14.0, r[2] - 42.0, cy, Align::Start, k.ink);
                skin::icon(ui, "chevron-down", r[0] + r[2] - 17.0, cy, 15.0, k.icon);
                ui.name(&format!("{}, {}", tr(lang, "settings.font"), s.font));
                if ui.clicked(r) {
                    self.menu = Some(r);
                    self.trap(ui, lucent_render::FONTS.iter().position(|f| *f == s.font).unwrap_or(0));
                }
            }
            Custom::TraySize => self.tray_size_block(ui, r, s, p),
            Custom::SaveRecipe => {
                let save = bi(lang, "", "Save");
                let sw = button_w(ui, save);
                let focused = self.focus == Some(Focus::Preset);
                let name = self.preset_name.clone();
                if self.entry(ui, [r[0], r[1], r[2] - sw - 8.0, FIELD_H], &name, tr(lang, "recipes.nameField"), focused, tr(lang, "recipes.nameField")) {
                    self.focus_on(Focus::Preset, String::new(), s, p);
                    self.preset_error = false;
                }
                if k.button(ui, [r[0] + r[2] - sw, r[1], sw, FIELD_H], save, Face::Go) {
                    self.save_preset(s, p);
                }
                if self.preset_error {
                    ui.label(bi(lang, "", "Give it a name you have not used yet."), 12.0, 400, r[0], r[2], r[1] + FIELD_H + 13.0, Align::Start, k.link);
                }
            }
            Custom::Presets => self.own_recipes(ui, r, s, p, lang),
            Custom::Recipes => {
                let lines = self.recipe_h(ui, r[2], lang).1;
                let w = (r[2] - 24.0) / 3.0;
                for (n, rc) in RECIPES.iter().enumerate() {
                    let a = [r[0] + n as f32 * (w + 12.0), r[1], w, r[3]];
                    ui.quad(Quad::new(a[0], a[1], a[2], a[3], k.ctl).radius(14.0));
                    skin::mini(ui, [a[0] + 9.0, a[1] + 9.0, w - 18.0, 58.0], rc.theme, rc.layout.len().min(6), rc.position == "top");
                    ui.label(&rc.name(lang), 13.5, 600, a[0] + 13.0, w - 26.0, a[1] + 85.0, Align::Start, k.ink);
                    for (l, line) in self.wrap_text(ui, &rc.desc(lang), 12.0, w - 26.0).iter().take(lines).enumerate() {
                        ui.label(line, 12.0, 400, a[0] + 13.0, w - 26.0, a[1] + 104.0 + l as f32 * 18.0, Align::Start, k.muted);
                    }
                    let apply = tr(lang, "recipes.apply");
                    let bw = button_w(ui, apply);
                    ui.name(&format!("{apply}: {}", rc.name(lang)));
                    if k.button(ui, [a[0] + 13.0, a[1] + a[3] - 41.0, bw, 30.0], apply, Face::Raised) {
                        self.confirm = Some(n);
                        self.trap(ui, 1);
                    }
                }
            }
            Custom::Modules => self.modules_block(ui, r, s, p, lang),
            Custom::Weather => self.city_block(ui, custom, r, s, c, p),
            Custom::About => {
                skin::mark(ui, [r[0], r[1] + 14.0, 92.0, 92.0]);
                ui.label("Airybar", 26.0, 650, r[0] + 112.0, r[2] - 112.0, r[1] + 50.0, Align::Start, k.ink);
                ui.label(&format!("v{}", env!("CARGO_PKG_VERSION")), 13.0, 400, r[0] + 112.0, r[2] - 112.0, r[1] + 75.0, Align::Start, k.muted);
            }
        }
    }

    /// The user's own recipes: apply one, or remove it (asked twice).
    fn own_recipes(&mut self, ui: &mut Ui, r: [f32; 4], s: &mut Settings, p: &mut Pending, lang: Lang) {
        let k = self.k;
        let apply = tr(lang, "recipes.apply");
        let aw = button_w(ui, apply);
        let mut top = r[1];
        for (name, bundle) in &self.presets {
            let deleting = self.remove_preset.as_ref() == Some(name);
            let remove = tr(lang, if deleting { "common.delete" } else { "common.remove" });
            let rw = button_w(ui, remove);
            let end = r[0] + r[2];
            ui.label(name, 13.5, 500, r[0], (r[2] - aw - rw - 28.0).max(0.0), top + 21.0, Align::Start, k.ink);
            if k.button(ui, [end - rw - 8.0 - aw, top + 5.0, aw, FIELD_H], apply, Face::Plain) {
                self.remove_preset = None;
                if let Some(items) = crate::presets::apply(bundle, s) {
                    self.preset_error = false;
                    p.changed = true;
                    p.cmds.push(Do::Layout(items));
                } else {
                    self.preset_error = true;
                }
            }
            if k.button(ui, [end - rw, top + 5.0, rw, FIELD_H], remove, if deleting { Face::Go } else { Face::Plain }) {
                if deleting {
                    p.cmds.push(Do::Preset(name.clone(), None));
                } else {
                    self.remove_preset = Some(name.clone());
                }
            }
            top += 42.0;
        }
    }

    fn modules_block(&mut self, ui: &mut Ui, r: [f32; 4], s: &mut Settings, p: &mut Pending, lang: Lang) {
        let k = self.k;
        // « Turn all on » while some are off: a whole catalogue switched off by hand is a long way back.
        let all_on = tr(lang, "modules.allOn");
        let aw = if s.disabled_modules.is_empty() { 0.0 } else { button_w(ui, all_on) + 10.0 };
        let focused = self.focus == Some(Focus::Modules);
        let text = self.modules.clone();
        if self.entry(ui, [r[0], r[1], (r[2] - aw).min(360.0), FIELD_H], &text, tr(lang, "modules.filter"), focused, tr(lang, "modules.filter")) {
            self.focus_on(Focus::Modules, String::new(), s, p);
        }
        if aw > 0.0 && k.button(ui, [r[0] + r[2] - aw + 10.0, r[1], aw - 10.0, FIELD_H], all_on, Face::Plain) {
            s.disabled_modules.clear();
            p.changed = true;
        }
        let groups = self.module_groups(lang);
        if groups.is_empty() {
            ui.label(bi(lang, "", "No matching module"), 13.0, 400, r[0], r[2], r[1] + FIELD_H + 24.0, Align::Start, k.muted);
        }
        let col = (r[2] - GAP) / 2.0;
        let mut y = r[1] + FIELD_H;
        for (name, mods) in groups {
            ui.label(name, 12.5, 600, r[0], r[2], y + 23.0, Align::Start, k.muted);
            y += 34.0;
            for (n, d) in mods.iter().enumerate() {
                let cell = [r[0] + (n % 2) as f32 * (col + GAP), y + (n / 2) as f32 * 40.0, col, 40.0];
                let on = !s.disabled_modules.iter().any(|m| m == d.id);
                let cy = cell[1] + 20.0;
                ui.label(picker::name(lang, d), 13.5, 500, cell[0], col - 58.0, cy, Align::Start, if on { k.ink } else { k.muted });
                let id = d.id.bytes().fold(0x9e37_79b9_7f4a_7c15u64, |h, b| h.wrapping_mul(0x1000_0000_01b3) ^ b as u64);
                if k.switch(ui, id, cell[0] + col - skin::SWITCH[0], cy, on) {
                    if on {
                        s.disabled_modules.push(d.id.into());
                    } else {
                        s.disabled_modules.retain(|m| m != d.id);
                    }
                    p.changed = true;
                }
            }
            y += mods.len().div_ceil(2) as f32 * 40.0;
        }
    }

    /// Type a city, pick one of those found: its name and place go into the two settings below.
    fn city_block(&mut self, ui: &mut Ui, custom: Custom, r: [f32; 4], s: &mut Settings, c: &Ctx, p: &mut Pending) {
        let (lang, k) = (c.lang, self.k);
        let focus = Focus::Place(custom);
        let focused = self.focus == Some(focus);
        let text = if focused { self.place.clone() } else { String::new() };
        let f = [r[0], r[1], r[2], FIELD_H];
        if self.entry(ui, f, &text, tr(lang, "weather.searchCity"), focused, tr(lang, "weather.searchCity")) {
            self.place.clear();
            self.focus_on(focus, String::new(), s, p);
        }
        if !focused {
            return;
        }
        self.zone = Some(r);
        let (found, error) = self.place_results(c);
        let mut y = f[1] + FIELD_H + 6.0;
        let mut pick = None;
        for (n, (title, sub, _)) in found.iter().take(5).enumerate() {
            let row = [r[0], y, r[2], 32.0];
            if ui.hovered(row) {
                ui.quad(Quad::new(row[0], row[1], row[2], row[3], k.ctl).radius(10.0));
            }
            let w = r[2] / 2.0 - 12.0;
            ui.label(sub, 12.0, 400, r[0] + r[2] / 2.0, w, y + 16.0, Align::End, k.muted);
            ui.label(title, 13.0, 500, r[0] + 11.0, w, y + 16.0, Align::Start, k.ink);
            if ui.clicked(row) {
                pick = Some(n);
            }
            y += 34.0;
        }
        if error {
            ui.label(tr(lang, "settings.status.error"), 12.0, 400, r[0] + 11.0, r[2], y + 12.0, Align::Start, k.muted);
        }
        if let Some(Place::City { name, lat, lon }) = pick.and_then(|n| found.into_iter().nth(n)).map(|x| x.2) {
            s.providers.weather_city = name;
            (s.providers.weather_latitude, s.providers.weather_longitude) = (lat, lon);
            p.changed = true;
            self.place.clear();
            self.focus = None;
            self.refocused = true;
        }
    }

    // ------------------------------------------------ over the window

    /// A menu or a question is open: only it answers.
    fn modal(&self) -> bool {
        self.menu.is_some() || self.confirm.is_some()
    }

    /// Opened with the keyboard: the focus goes in, to its `n`-th control, and comes back when it closes.
    fn trap(&mut self, ui: &mut Ui, n: usize) {
        self.back = ui.input.kb_focus;
        ui.input.kb_focus = self.back.map(|_| n);
        ui.moving = true;
    }

    fn close_modal(&mut self, input: &mut crate::widgets::ui::Input) {
        (self.menu, self.confirm) = (None, None);
        input.kb_focus = self.back.take();
    }

    fn over(&mut self, ui: &mut Ui, r: [f32; 4], s: &mut Settings, p: &mut Pending, lang: Lang) {
        ui.on_top();
        // The window does not move under an open menu.
        self.hot.push(r);
        let k = self.k;
        let sheet = [r[0] + SIDE, r[1] + EDGE, r[2] - SIDE - EDGE, r[3] - 2.0 * EDGE];
        let mut done = false;
        let mut card = [0.0; 4];
        if let Some(at) = self.menu {
            const ROW: f32 = 30.0;
            let h = lucent_render::FONTS.len() as f32 * ROW + 10.0;
            // Under its button, or over it near the window's foot.
            let y = if at[1] + at[3] + 5.0 + h < sheet[1] + sheet[3] { at[1] + at[3] + 5.0 } else { (at[1] - 5.0 - h).max(sheet[1] + 6.0) };
            card = [at[0], y, at[2], h];
            k.float(ui, card, 13.0);
            for (n, f) in lucent_render::FONTS.iter().enumerate() {
                let b = [card[0] + 5.0, y + 5.0 + n as f32 * ROW, card[2] - 10.0, ROW];
                let on = s.font == *f;
                if ui.hovered(b) {
                    ui.quad(Quad::new(b[0], b[1], b[2], b[3], k.ctl).radius(8.0));
                }
                ui.label(f, 13.0, if on { 600 } else { 400 }, b[0] + 9.0, b[2] - 36.0, b[1] + ROW / 2.0, Align::Start, k.ink);
                if on {
                    skin::icon(ui, "check", b[0] + b[2] - 16.0, b[1] + ROW / 2.0, 15.0, k.link);
                }
                ui.choice(on);
                if ui.clicked(b) {
                    done = true;
                    if !on {
                        s.font = (*f).into();
                        p.changed = true;
                    }
                }
            }
        } else if let Some(n) = self.confirm {
            let rc = &RECIPES[n];
            let veil = with_alpha(k.sheet, 0.76);
            ui.quad(Quad::new(sheet[0], sheet[1], sheet[2], sheet[3], veil).radius(16.0));
            let w = 360.0f32.min(sheet[2] - 40.0);
            let lines = self.wrap_text(ui, tr(lang, "recipes.confirmHint"), 13.0, w - 40.0);
            let h = 20.0 + 22.0 + 5.0 + lines.len() as f32 * 19.0 + 16.0 + FIELD_H + 20.0;
            card = [sheet[0] + (sheet[2] - w) / 2.0, sheet[1] + (sheet[3] - h) / 2.0, w, h];
            k.float(ui, card, 18.0);
            let (x, y) = (card[0] + 20.0, card[1] + 20.0);
            ui.label(&ui_fill(lang, "recipes.confirmTitle", &[("name", &rc.name(lang))]), 15.0, 650, x, w - 40.0, y + 11.0, Align::Start, k.ink);
            for (i, l) in lines.iter().enumerate() {
                ui.label(l, 13.0, 400, x, w - 40.0, y + 36.5 + i as f32 * 19.0, Align::Start, k.muted);
            }
            let (cancel, apply) = (tr(lang, "sysmenu.cancel"), tr(lang, "recipes.apply"));
            let (cw, aw) = (button_w(ui, cancel), button_w(ui, apply));
            let by = card[1] + h - 20.0 - FIELD_H;
            let end = card[0] + w - 20.0;
            done |= k.button(ui, [end - aw - 8.0 - cw, by, cw, FIELD_H], cancel, Face::Plain);
            if k.button(ui, [end - aw, by, aw, FIELD_H], apply, Face::Go) {
                rc.apply(s);
                p.changed = true;
                p.cmds.push(Do::Layout(rc.items()));
                done = true;
            }
        }
        // A press beside it closes it (not the one that opened it: that one came the frame before).
        done |= ui.input.press.is_some_and(|(x, y, _)| !inside(card, (x, y)));
        if done {
            self.close_modal(ui.input);
            ui.moving = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chosen_tab_shows_on_light_themes_too() {
        for (id, ink) in [("black", 1.0), ("beige", 1.0), ("liquid-glass", 1.0), ("frost", 0.0), ("old-rose", 0.0)] {
            assert_eq!(veil(&theme::theme(id, "#0A84FF"), 0.1)[0], ink, "{id}");
        }
    }

    #[test]
    fn the_ids_of_the_old_pages_open_where_their_settings_are_now() {
        let page = |id| Tab::parse(id).unwrap_or_else(|| panic!("{id}"));
        let holds = |id, key: &str| table().rows.iter().any(|r| r.tab == page(id) && matches!(r.label, Label::Key(k) if k == key));
        for (id, key) in [
            ("general", "settings.position"),
            ("general", "settings.nativeTaskbar"),
            ("appearance", "settings.glassStyle"),
            ("gaming", "settings.gameMode"),
            ("jeu", "settings.ecoMode"),
            ("widgets", "settings.lockWidgets"),
            ("modules", "modules.title"),
            ("advanced", "settings.storage"),
        ] {
            assert!(holds(id, key), "{id} no longer shows {key}");
        }
        assert_eq!((page("about"), page("report")), (Tab::About, Tab::About));
        for (id, tab) in [("dock", Tab::Dock), ("system", Tab::General), ("keys", Tab::Keys), ("performance", Tab::Performance)] {
            assert_eq!(page(id), tab);
        }
        assert_eq!(Tab::parse("nope"), None);
    }

    #[test]
    fn every_setting_of_the_old_window_is_still_there() {
        let tb = table();
        for key in "position visibility autoHideStyle desktopDoubleClickIcons dockSnap appAttentionFlash attentionStyle desktopOnly windowOverlap barStyle adaptiveKeepStretched \
                    autoBalanceSearch adaptiveSplitStretch dockOffset windowGap dockHeight dockExtraHeight allMonitors glassAllMonitors hideFullscreen hideMaximized keepOtherScreens \
                    appPreviewControls nativeTaskbar language dateFormat timeFormat showSeconds launchAtLogin winKeyMenu winKeySearch altTab altTabHover adminKeys searchHotkey \
                    winKeyOpensSearch glassStyle surface dayNight oldThemes legacy font frost dockRadius refraction glassTint accent accentWindows barText size iconMagnify iconMagnifyInPlace \
                    dimMinimized minimizedOpacity barOutline screenshotDock gameMode ecoMode addWidgets lockWidgets lockBarSize appsScope appsMax volumeStep cityLabel latLon units \
                    toggleHotspot toggleFocus toggleMic toggleSaver toggleDark pomodoroMinutes gpuMode gpuActive setupGuide dnd pollMinutes storage glassCapture restoreNow restoreQuit"
            .split_whitespace()
        {
            assert!(tb.rows.iter().any(|r| matches!(r.label, Label::Key(k) if k.strip_prefix("settings.") == Some(key))), "{key} is gone");
        }
        for key in ["sysmenu.bulge", "sysmenu.clear", "sysmenu.captureVisible", "frame.fit", "weather.searchCity", "modules.title", "recipes.saveCurrent"] {
            assert!(tb.rows.iter().any(|r| matches!(r.label, Label::Key(k) if k == key)), "{key} is gone");
        }
        let cmds: Vec<Cmd> = tb.rows.iter().filter_map(|r| if let Ctl::Actions(a) = r.ctl { Some(a.iter().map(|x| x.1)) } else { None }).flatten().collect();
        for c in [Cmd::Picker, Cmd::Wizard, Cmd::Restore, Cmd::Quit, Cmd::ExportLayout, Cmd::ImportLayout, Cmd::StartImage, Cmd::UseWindowsLogo, Cmd::ResetStartImage] {
            assert!(cmds.contains(&c), "{c:?} is gone");
        }
        // The day's, the night's and the plain theme are picked in one place, which offers every one of them.
        assert!((0..THEMES.len()).all(|i| !THEMES[i + 1..].contains(&THEMES[i])) && THEMES.len() == 13 && OLD_THEMES.len() == 9);
    }

    /// The window as the app draws it: `events` before each frame, the last frame's controls.
    fn frames(st: &mut State, s: &mut Settings, lang: Lang, input: &mut crate::widgets::ui::Input, w: f32) -> (Vec<crate::widgets::ui::A11y>, bool) {
        let data = Data::default();
        let mut p = Pending::default();
        st.k = skin::skin(look_dark(s), &s.accent);
        let nodes = crate::widgets::ui::pointer::with_ui(input, lang, |ui| {
            st.paint(ui, [0.0, 0.0, w, 680.0], s, &data, &mut p, lang);
            ui.input.kb_total = ui.kb_count();
            ui.take_a11y()
        });
        (nodes, p.changed)
    }

    fn click(input: &mut crate::widgets::ui::Input, at: [f32; 4]) {
        let p = (at[0] + at[2] / 2.0, at[1] + at[3] / 2.0);
        input.pointer_down(crate::dock::Button::Left, p);
        input.pointer_up(crate::dock::Button::Left, p);
    }

    #[test]
    fn every_page_draws_and_names_its_controls() {
        use accesskit::Role;
        for lang in [Lang::En, Lang::Zh] {
            for w in [1000.0, 640.0] {
                for tab in NAV.into_iter().flatten() {
                    // Every row that can show does.
                    let mut s = Settings { adaptive_bar: true, app_attention_flash: true, bars_per_screen: true, auto_theme: "windows".into(), tray_flyout_follow_bar: false, ..Settings::default() };
                    let mut st = State::new(*tab, 0);
                    (st.screens, st.old_open) = (2, true);
                    let mut input = Default::default();
                    frames(&mut st, &mut s, lang, &mut input, w);
                    let (nodes, changed) = frames(&mut st, &mut s, lang, &mut input, w);
                    assert!(!changed, "{tab:?} changes a setting by being looked at");
                    let stops: Vec<_> = nodes.iter().filter(|n| n.stop.is_some()).collect();
                    assert!(stops.len() > 14, "{tab:?}: {}", stops.len());
                    assert!(stops.iter().all(|n| !n.name.is_empty()), "{tab:?} has a control without a name");
                    // A switch is called what its row is, not the end of its hint.
                    let titles: Vec<String> = table().rows.iter().map(|r| r.label.text(lang)).chain(picker::CATALOG.iter().map(|d| picker::name(lang, d).to_string())).collect();
                    for n in stops.iter().filter(|n| matches!(n.role, Role::Switch | Role::Slider | Role::TextInput)) {
                        assert!(titles.contains(&n.name) || [tr(lang, "settings.search"), tr(lang, "modules.filter"), tr(lang, "recipes.nameField")].contains(&n.name.as_str()), "{tab:?}: « {} »", n.name);
                    }
                }
            }
        }
    }

    #[test]
    fn the_window_look_is_picked_at_the_foot_of_the_sidebar() {
        let mut s = Settings { theme: "cobalt".into(), ..Settings::default() };
        let mut st = State::new(Tab::About, 0);
        let mut input = Default::default();
        for (name, look, dark) in [("Dark", "dark", true), ("Light", "light", false), ("Follow Windows", "auto", false)] {
            let (nodes, _) = frames(&mut st, &mut s, Lang::En, &mut input, 1000.0);
            click(&mut input, nodes.iter().find(|n| n.stop.is_some() && n.name == name).expect(name).rect);
            assert!(frames(&mut st, &mut s, Lang::En, &mut input, 1000.0).1);
            assert_eq!((s.settings_look.as_str(), s.theme.as_str()), (look, "cobalt"), "the bar's theme is its own");
            assert!(look == "auto" || look_dark(&s) == dark);
        }
    }

    #[test]
    fn a_theme_goes_to_the_part_of_the_day_being_edited() {
        let mut s = Settings { auto_theme: "sun".into(), theme: "frost".into(), day_theme: "frost".into(), night_theme: "black".into(), ..Settings::default() };
        let mut st = State::new(Tab::Appearance, 0);
        st.night = Some(true);
        assert_eq!(st.theme_now(&s), "black");
        st.set_theme(&mut s, "cobalt");
        assert_eq!((s.theme.as_str(), s.day_theme.as_str(), s.night_theme.as_str()), ("frost", "frost", "cobalt"));
        // A glass style comes with its theme, for the same part of the day.
        st.set_style(&mut s, "smoked");
        assert_eq!((s.theme.as_str(), s.night_theme.as_str(), s.glass_tint.as_str(), st.style_now(&s)), ("frost", "matte-glass", "smoke", Some("smoked")));
        // One theme for day and night, or one screen's own bar: the bar's theme.
        st.target = 1;
        st.set_theme(&mut s, "rose");
        assert_eq!((s.theme.as_str(), s.day_theme.as_str(), st.theme_now(&s)), ("rose", "frost", "rose"));
        (st.target, s.auto_theme) = (0, "off".into());
        st.set_theme(&mut s, "teal");
        assert_eq!((s.theme.as_str(), s.day_theme.as_str()), ("teal", "frost"));
    }

    #[test]
    fn a_setting_scrolled_under_the_title_is_not_clicked_through_it() {
        let mut s = Settings::default();
        let mut st = State::new(Tab::Dock, 0);
        let mut input = crate::widgets::ui::Input::default();
        let before = serde_json::to_string(&s).unwrap();
        frames(&mut st, &mut s, Lang::En, &mut input, 1000.0);
        for off in (0..700).step_by(20) {
            input.scroll.insert(PANE, off as f32);
            input.anim.clear();
            frames(&mut st, &mut s, Lang::En, &mut input, 1000.0);
            // The switches' column, on the empty part of the title.
            click(&mut input, [940.0, 66.0, 2.0, 2.0]);
            frames(&mut st, &mut s, Lang::En, &mut input, 1000.0);
        }
        assert_eq!(serde_json::to_string(&s).unwrap(), before);
    }

    #[test]
    fn the_font_menu_keeps_the_rest_of_the_window_still_and_gives_the_keyboard_back() {
        let mut s = Settings::default();
        let mut st = State::new(Tab::Appearance, 0);
        let mut input = crate::widgets::ui::Input::default();
        let (nodes, _) = frames(&mut st, &mut s, Lang::En, &mut input, 1000.0);
        let font = nodes.iter().find(|n| n.stop.is_some() && n.name.starts_with("Font, ")).expect("the font button").stop;
        (input.kb_focus, input.kb_activate) = (font, true);
        frames(&mut st, &mut s, Lang::En, &mut input, 1000.0);
        assert!(st.modal());
        let (nodes, _) = frames(&mut st, &mut s, Lang::En, &mut input, 1000.0);
        let names: Vec<_> = nodes.iter().filter(|n| n.stop.is_some()).map(|n| n.name.as_str()).collect();
        assert_eq!(names, lucent_render::FONTS, "only the menu has the keyboard");
        assert_eq!(input.kb_focus, Some(0));
        (input.kb_focus, input.kb_activate) = (Some(1), true);
        assert!(frames(&mut st, &mut s, Lang::En, &mut input, 1000.0).1);
        assert_eq!((s.font.as_str(), st.modal(), input.kb_focus), ("Segoe UI", false, font));
    }

    #[test]
    fn search_finds_themes_modules_and_what_the_old_names_were() {
        let first = |q| search(Lang::Zh, q).first().map(|&i| table().rows[i].label.text(Lang::Zh));
        assert_eq!(first("霜色").as_deref(), Some("表面"));
        let themes = |q| search(Lang::Zh, q).iter().any(|&i| matches!(table().rows[i].ctl, Ctl::Custom(Custom::Themes)));
        assert!(themes("夜间主题") && themes("日间主题"));
        assert_eq!(first("wifi").as_deref(), Some("Wi-Fi"));
        let mut st = State::new(Tab::Appearance, 0);
        st.query = "世界时钟".into();
        let i = *search(Lang::Zh, &st.query).iter().find(|&&i| matches!(table().rows[i].ctl, Ctl::Custom(Custom::Modules))).expect("a module by its name");
        st.go(i, Lang::Zh);
        assert_eq!((st.tab, st.modules.as_str(), st.query.as_str()), (Tab::Modules, "世界时钟", ""));
    }

    #[test]
    fn legacy_mode_puts_the_look_back() {
        let mut s = Settings::default();
        s.font = "Georgia".into();
        s.theme = "cobalt".into();
        s.glass_frost_level = 0.7;
        set_legacy(&mut s, true);
        assert!(s.legacy_mode && s.font == "Segoe UI" && s.theme == "liquid-glass" && (s.glass_frost_level - 0.2).abs() < 1e-9);
        set_legacy(&mut s, false);
        assert!(!s.legacy_mode && s.font == "Georgia" && s.theme == "cobalt" && (s.glass_frost_level - 0.7).abs() < 1e-9);
    }

    #[test]
    fn choosing_always_visible_clears_desktop_only_without_changing_fullscreen() {
        let row = table().rows.iter().find(|r| matches!(r.label, Label::Key("settings.visibility"))).unwrap();
        let Ctl::Seg { get, set, .. } = row.ctl else { panic!("visibility selector missing") };
        for hide_on_fullscreen in [false, true] {
            for auto_hide_dock in [false, true] {
                let mut s = Settings { desktop_only: true, auto_hide_dock, hide_on_fullscreen, ..Settings::default() };
                assert_ne!(get(&s), "always");
                set(&mut s, "always");
                assert_eq!(get(&s), "always");
                assert!(!s.auto_hide_dock && !s.desktop_only);
                assert_eq!(s.hide_on_fullscreen, hide_on_fullscreen);
            }
        }
    }

    #[test]
    fn old_themes_have_their_own_colour_and_a_plain_start_tile() {
        for id in OLD_THEMES {
            let (old, new) = (theme::theme(id, "#0A84FF"), theme::theme(id.trim_start_matches("old-"), "#0A84FF"));
            assert!(old.id == id && old.icon_theme && old.surface != new.surface, "{id}");
            assert!(crate::widgets::brand::stone_image(id).is_none(), "{id}");
        }
    }

    fn has(key: &str) -> bool {
        ui_dyn(Lang::En, key).is_some()
    }

    #[test]
    fn every_label_hint_and_choice_has_its_text() {
        let tb = table();
        for sec in &tb.secs {
            if let Label::Key(k) = sec.title {
                assert!(has(k), "section {k}");
            }
            if let Some(d) = sec.desc {
                assert!(has(d), "section description {d}");
            }
        }
        for row in &tb.rows {
            if let Label::Key(k) = row.label {
                assert!(has(k), "row {k}");
            }
            if let Some(h) = row.hint {
                assert!(has(h), "hint {h}");
            }
            match row.ctl {
                Ctl::Seg { values, name, .. } => {
                    for v in values {
                        let n = name(Lang::En, v);
                        // Numbers may show as they are; words must come from the dictionaries.
                        let plain = v.chars().all(|ch| ch.is_ascii_digit());
                        assert!(plain || (n != *v && !n.is_empty()), "choice {v} has no text ({n})");
                    }
                }
                Ctl::Actions(list) => list.iter().for_each(|(l, _)| assert!(matches!(l, Label::Raw(_)) || !matches!(l, Label::Key(k) if !has(k)), "{l:?}")),
                Ctl::Info(_, Some((Label::Key(k), _))) => assert!(has(k), "{k}"),
                _ => {}
            }
        }
        // Raw text is the same in every language: names only (French settings showed up in all of them).
        let names: Vec<&str> = vec!["Airybar", "Wi-Fi", "Bluetooth"];
        let all: Vec<Label> = tb.secs.iter().map(|s| s.title).chain(tb.rows.iter().map(|r| r.label)).collect();
        for l in &all {
            if let Label::Raw(text) = l {
                assert!(names.contains(text), "« {text} » is not translated");
            }
        }
        let keys = tb.rows.iter().filter_map(|r| if let Ctl::Keys(k) = r.ctl { Some(k) } else { None }).flatten();
        let buttons = tb.rows.iter().filter_map(|r| if let Ctl::Actions(a) = r.ctl { Some(a) } else { None }).flatten().map(|(l, _)| l);
        for l in all.iter().chain(keys).chain(buttons) {
            if let Label::En(en) = l {
                assert_ne!(bi(Lang::Zh, "", en), *en, "« {en} » has no Chinese");
            }
        }
        for k in ["settings.title", "settings.search", "modules.filter", "recipes.apply", "recipes.confirmTitle", "recipes.confirmHint", "sysmenu.cancel", "weather.searchCity"] {
            assert!(has(k), "{k}");
        }
        for tab in NAV.into_iter().flatten() {
            assert!(tab_label(Lang::En, *tab).is_ascii() && !tab_label(Lang::Zh, *tab).is_ascii(), "{tab:?}");
        }
        for r in &RECIPES {
            assert!(has(&format!("recipes.{}.name", r.id)) && has(&format!("recipes.{}.desc", r.id)), "recipe {}", r.id);
        }
    }

    #[test]
    fn every_tab_has_rows() {
        let tb = table();
        for tab in NAV.into_iter().flatten() {
            assert!(tb.rows.iter().any(|r| r.tab == *tab), "{tab:?} is empty");
        }
        for r in &tb.rows {
            assert_eq!(tb.secs[r.sec].tab, r.tab, "a section spans two tabs");
        }
    }

    #[test]
    fn glass_styles_round_trip() {
        let mut s = Settings::default();
        for id in STYLE_IDS {
            apply_style(&mut s, id);
            assert_eq!(style_of(&s), Some(id));
        }
        s.glass_frost_level = 0.42;
        assert_eq!(style_of(&s), None);
    }

    #[test]
    fn pills_wrap_onto_new_lines() {
        let (pos, lines) = wrap(&[40.0, 40.0, 40.0], 100.0);
        assert_eq!(lines, 2);
        assert_eq!(pos, vec![(0.0, 0), (46.0, 0), (0.0, 1)]);
        // A pill wider than the line still gets one of its own.
        assert_eq!(wrap(&[150.0, 20.0], 100.0).1, 2);
        assert_eq!(wrap(&[], 100.0).1, 1);
    }

    #[test]
    fn search_finds_settings_in_both_languages() {
        let first = |lang, q| search(lang, q).first().map(|&i| table().rows[i].label).map(|l| l.text(Lang::En));
        assert_eq!(first(Lang::Zh, "全屏游戏和视频").as_deref(), Some(tr(Lang::En, "settings.hideFullscreen")));
        assert_eq!(first(Lang::Zh, "fullscreen").as_deref(), Some(tr(Lang::En, "settings.hideFullscreen")));
        assert!(search(Lang::En, "zzzzqqq").is_empty());
    }

    #[test]
    fn glass_size_presets_and_dial_share_the_dock_height() {
        let rows = &table().rows;
        let preset_row = rows.iter().position(|row| row.tab == Tab::Appearance && matches!(row.label, Label::Key("settings.size"))).unwrap();
        let Ctl::Seg { values, get: selected, set: select, .. } = rows[preset_row].ctl else { panic!("expected size presets") };
        let Ctl::Slider { get: height, set: drag, min, max, step, .. } = rows[preset_row + 1].ctl else { panic!("expected size dial below presets") };
        assert_eq!((min, max, step), (30.0, 96.0, 1.0));

        let mut settings = Settings { size: "61/12".into(), ..Settings::default() };
        assert_eq!(height(&settings), 61.0);
        for (&preset, px) in values.iter().zip([34.0, 40.0, 48.0, 58.0]) {
            select(&mut settings, preset);
            assert_eq!(height(&settings), px);
            assert_eq!(selected(&settings), preset);
            assert_eq!(settings.dock_extra_height(), 12.0);

            drag(&mut settings, px + step);
            assert_eq!(height(&settings), px + step);
            assert!(!values.contains(&selected(&settings).as_str()));
            drag(&mut settings, px);
            assert_eq!(selected(&settings), preset);
            assert_eq!(settings.dock_extra_height(), 12.0);
        }
    }

    #[test]
    fn extra_height_changes_padding_without_rescaling_icons() {
        let row = table().rows.iter().find(|row| matches!(row.label, Label::Key("settings.dockExtraHeight"))).unwrap();
        let Ctl::Slider { get, set, min, max, step, .. } = row.ctl else { panic!("expected padding dial") };
        assert_eq!((min, max, step), (0.0, MAX_BAR_EXTRA, 1.0));
        let mut s = Settings { size: "40".into(), ..Settings::default() };
        set(&mut s, 12.0);
        assert_eq!((s.dock_content_height(), get(&s), s.dock_height()), (40.0, 12.0, 52.0));
        set_dock_height_from_dial(&mut s, 53.0);
        assert_eq!((get(&s), s.dock_height()), (12.0, 65.0));
        set(&mut s, 0.0);
        assert_eq!((get(&s), s.dock_height()), (0.0, 53.0));
    }

    #[test]
    fn tray_icon_size_presets_and_slider_share_the_pixel_size() {
        let dock_size = theme::size("medium");
        let default_px = crate::widgets::tray::default_icon_px(&dock_size);
        let mut s = Settings::default();

        set_tray_icon_px(&mut s, &dock_size, crate::widgets::tray::TRAY_SMALL_PX);
        assert_eq!(s.tray_icon_size, "small");
        set_tray_icon_px(&mut s, &dock_size, default_px);
        assert_eq!(s.tray_icon_size, "medium");
        set_tray_icon_px(&mut s, &dock_size, crate::widgets::tray::TRAY_LARGE_PX);
        assert_eq!(s.tray_icon_size, "large");

        // Custom pixel value outside presets round-trips through Settings::parse.
        set_tray_icon_px(&mut s, &dock_size, 20.0);
        assert_eq!(s.tray_icon_size, "20");
        let (back, _) = Settings::parse(&serde_json::to_string(&s).unwrap());
        assert_eq!(back.tray_icon_size, "20");
        assert_eq!(crate::widgets::tray::tray_icon_px(&dock_size, &back.tray_icon_size), 20.0);

        // Out-of-range inputs clamp cleanly to [MIN_TRAY_ICON_SIZE, MAX_TRAY_ICON_SIZE].
        set_tray_icon_px(&mut s, &dock_size, 4.0);
        assert_eq!(s.tray_icon_size, "14");
        set_tray_icon_px(&mut s, &dock_size, 99.0);
        assert_eq!(s.tray_icon_size, "36");
    }

    #[test]
    fn recipes_use_known_widgets_and_sizes() {
        for r in &RECIPES {
            let items = r.items();
            // A desktop has no battery: that tile never makes it out of the recipe.
            let layout: Vec<(&str, &str)> = r.layout.iter().copied().filter(|(w, _)| *w != "battery" || lucent_core::win32::power::has_battery()).collect();
            assert_eq!(items.len(), layout.len());
            for (it, (w, span)) in items.iter().zip(layout) {
                let d = picker::CATALOG.iter().find(|d| d.id == w).unwrap_or_else(|| panic!("{w}"));
                assert!(d.sizes.contains(&span), "{w} {span}");
                assert!(it.instance.starts_with(w));
            }
            let mut s = Settings::default();
            r.apply(&mut s);
            assert_eq!(s.theme, r.theme);
        }
    }

    #[test]
    fn number_fields_ignore_what_is_not_a_number() {
        let tb = table();
        let poll = tb.rows.iter().find(|r| matches!(r.label, Label::Key("settings.pollMinutes"))).expect("poll row");
        let Ctl::Text(f, _) = poll.ctl else { panic!("poll is a field") };
        let mut s = Settings::default();
        (f.set)(&mut s, "abc");
        assert_eq!(s.providers.poll_minutes, Settings::default().providers.poll_minutes);
        (f.set)(&mut s, "500");
        assert_eq!(s.providers.poll_minutes, 120);
        (f.set)(&mut s, " 7 ");
        assert_eq!((f.get)(&s), "7");
    }

    #[test]
    fn window_gap_follows_work_area_reservation() {
        let row = table().rows.iter().find(|r| matches!(r.label, Label::Key("settings.windowGap"))).unwrap();
        let mut s = Settings { window_overlap: "reserve".into(), auto_hide_dock: false, taskbar_mode: "completely_hidden".into(), ..Settings::default() };
        assert!((row.show)(&s));
        s.taskbar_mode = "native".into();
        assert!(!(row.show)(&s));
        s.taskbar_mode = "auto_hide".into();
        s.auto_hide_dock = true;
        assert!(!(row.show)(&s));
    }

    #[test]
    fn slider_ends_survive_the_load_clamps() {
        // A radius slider down to 0 showed « 7 px » that the next load clamped back to 8.
        for row in &table().rows {
            let Ctl::Slider { get, set, min, max, .. } = row.ctl else { continue };
            for v in [min, max] {
                let mut s = Settings::default();
                set(&mut s, v);
                let (back, _) = Settings::parse(&serde_json::to_string(&s).unwrap());
                assert_eq!(get(&back), v, "{:?}", row.label.text(Lang::En));
            }
        }
    }
}

#[cfg(test)]
mod accent_spectrum {
    use super::*;

    #[test]
    fn hues_round_trip_through_the_hex_accent() {
        assert_eq!(hue_hex(0.0), "#FF2626");
        let mut s = Settings::default();
        for h in [0.0, 37.0, 120.0, 200.0, 285.0, 359.0] {
            s.accent = hue_hex(h);
            assert!((accent_hue(&s) - h).abs() <= 1.0, "{h} -> {} -> {}", s.accent, accent_hue(&s));
        }
    }
}
