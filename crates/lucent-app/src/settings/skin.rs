//! The look of the Settings window: a clear-sky light one and a dusk-blue dark one, its controls (switch, segments,
//! slider, buttons, swatches) and the pictures of its Appearance page (the preview of the bar, the theme swatches).
//! Everything is painted from quads each frame; the stones are small crops of the bar's own (`stone_mips`).

use chrono::{Local, NaiveTime};
use lucent_core::i18n::Lang;
use lucent_core::storage::settings::Settings;
use lucent_render::{ICON_SIZE, Quad, Rgba};

use crate::ui::icons::{layer_mips, lucide_key, premultiply};
use crate::ui::paint::Align;
use crate::ui::theme::{self, Theme, from_oklab, ink_on, oklab, with_alpha};
use crate::widgets::caret::Caret;
use crate::widgets::ui::Ui;
use crate::widgets::{brand, format};

const WHITE: Rgba = [1.0; 4];
const BLACK: Rgba = [0.0, 0.0, 0.0, 1.0];

const fn c(rgb: u32) -> Rgba {
    [(rgb >> 16 & 0xFF) as f32 / 255.0, (rgb >> 8 & 0xFF) as f32 / 255.0, (rgb & 0xFF) as f32 / 255.0, 1.0]
}

const fn ca(rgb: u32, a: f32) -> Rgba {
    let [r, g, b, _] = c(rgb);
    [r, g, b, a]
}

/// `a` with `t` of `b` in it (OKLab, so a tint does not go grey on the way).
fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let (x, y) = (oklab(a), oklab(b));
    from_oklab([x[0] + (y[0] - x[0]) * t, x[1] + (y[1] - x[1]) * t, x[2] + (y[2] - x[2]) * t], a[3] + (b[3] - a[3]) * t)
}

#[derive(Clone, Copy, Debug)]
pub struct Skin {
    pub dark: bool,
    /// The window behind the sheet: top left, bottom right.
    win: [Rgba; 2],
    rim: Rgba,
    /// The sheet the settings are on.
    pub sheet: Rgba,
    pub line: Rgba,
    pub ctl: Rgba,
    pub ctl_hover: Rgba,
    /// A switch that is off, the rest of a slider's track.
    pub off: Rgba,
    /// The picked segment, and its edge.
    pub thumb: Rgba,
    thumb_edge: Rgba,
    pub ink: Rgba,
    pub muted: Rgba,
    pub icon: Rgba,
    shadow: Rgba,
    /// Search field and look switch, on the window itself.
    pub well: Rgba,
    /// The open page in the sidebar.
    nav: Rgba,
    pub accent: Rgba,
    /// The accent as an ink: dark enough on the light sheet, light enough on the dark one.
    pub link: Rgba,
    /// The accent under text (the main button), and that text.
    pub go: Rgba,
    pub on_go: Rgba,
}

pub fn skin(dark: bool, accent: &str) -> Skin {
    let accent = theme::hex(accent).unwrap_or(c(0x0A84FF));
    let on_go = ink_on(accent);
    let go = if on_go == WHITE { mix(accent, BLACK, 0.16) } else { accent };
    if dark {
        Skin {
            dark,
            win: [c(0x303B53), c(0x2A3244)],
            rim: c(0x46526A),
            sheet: c(0x333C4D),
            line: c(0x434D60),
            ctl: c(0x414C5F),
            ctl_hover: c(0x4D596E),
            off: c(0x5D6A80),
            thumb: c(0x5F6E87),
            thumb_edge: c(0x7484A0),
            ink: c(0xF0F4FA),
            muted: c(0xB8C2D1),
            icon: c(0xA9B6C8),
            shadow: ca(0x080C16, 0.34),
            well: ca(0xFFFFFF, 0.08),
            nav: c(0x46526A),
            accent,
            link: mix(accent, WHITE, 0.42),
            go,
            on_go,
        }
    } else {
        Skin {
            dark,
            win: [c(0xD5E6F7), c(0xE9EFF6)],
            rim: ca(0xFFFFFF, 0.7),
            sheet: c(0xFDFEFF),
            line: c(0xE3E9F0),
            ctl: c(0xEBF1F7),
            ctl_hover: c(0xDFE8F1),
            off: c(0xC3CFDC),
            thumb: WHITE,
            thumb_edge: c(0xD3DDE8),
            ink: c(0x16202D),
            muted: c(0x546173),
            icon: c(0x5B6B7F),
            shadow: ca(0x264266, 0.16),
            well: ca(0xFDFEFF, 0.6),
            nav: c(0xFDFEFF),
            accent,
            link: mix(accent, c(0x0A1A30), 0.26),
            go,
            on_go,
        }
    }
}

impl Skin {
    /// The same colours for what the shared widgets paint themselves (text fields, lists, the panel's rim).
    pub fn theme(&self) -> Theme {
        let w = mix(self.win[0], self.win[1], 0.5);
        Theme {
            surface: w,
            border: self.line,
            card: self.sheet,
            card_hover: self.ctl,
            text: self.ink,
            muted: self.muted,
            faint: self.muted,
            track: self.off,
            menu: self.sheet,
            accent: self.accent,
            ..theme::theme(if self.dark { "obsidian" } else { "frost" }, "#0A84FF")
        }
    }

    pub fn window(&self, ui: &mut Ui, r: [f32; 4], radius: f32) {
        let mid = mix(self.win[0], self.win[1], 0.5);
        ui.quad(Quad::new(r[0], r[1], r[2], r[3], WHITE).radius(radius).ramp(2.0, [0.0, 0.31, 0.62], [self.win[0], mid, self.win[1]]).border(1.0, self.rim));
    }

    /// A raised area: `fill` over its soft shadow.
    pub fn raised(&self, ui: &mut Ui, r: [f32; 4], radius: f32, fill: Rgba, drop: f32, blur: f32) {
        ui.quad(Quad::new(r[0] + 1.0, r[1] + drop, r[2] - 2.0, r[3], self.shadow).radius(radius).soft(blur));
        ui.quad(Quad::new(r[0], r[1], r[2], r[3], fill).radius(radius));
    }

    /// A card over the window (menu, dialog).
    pub fn float(&self, ui: &mut Ui, r: [f32; 4], radius: f32) {
        ui.quad(Quad::new(r[0] + 4.0, r[1] + 10.0, r[2] - 8.0, r[3], ca(if self.dark { 0x060914 } else { 0x1E3A60 }, if self.dark { 0.5 } else { 0.26 })).radius(radius).soft(16.0));
        ui.quad(Quad::new(r[0], r[1], r[2], r[3], self.sheet).radius(radius).border(1.0, self.line));
    }

    /// A row of the sidebar: the open page is a raised pill.
    pub fn nav_row(&self, ui: &mut Ui, r: [f32; 4], on: bool) {
        if on {
            self.raised(ui, r, 11.0, self.nav, 2.0, 5.0);
        } else if ui.hovered(r) {
            let veil = if self.dark { ca(0xFFFFFF, 0.06) } else { with_alpha(self.sheet, 0.42) };
            ui.quad(Quad::new(r[0], r[1], r[2], r[3], veil).radius(11.0));
        }
    }

    /// The ring of what is picked, 2.5 px outside `r`.
    pub fn ring(&self, ui: &mut Ui, r: [f32; 4], radius: f32) {
        let o = 5.0;
        ui.quad(Quad::new(r[0] - o, r[1] - o, r[2] + 2.0 * o, r[3] + 2.0 * o, [0.0; 4]).radius(radius + o).border(2.5, self.accent));
    }

    pub fn switch(&self, ui: &mut Ui, id: u64, x: f32, cy: f32, on: bool) -> bool {
        let [w, h] = SWITCH;
        let r = [x, cy - h / 2.0, w, h];
        let (p, flip) = ui.switch_state(r, on, Some(id));
        ui.quad(Quad::new(r[0], r[1], w, h, mix(self.off, self.accent, p)).radius(h / 2.0));
        let k = h - 6.0;
        let kx = r[0] + 3.0 + (w - 6.0 - k) * p;
        ui.quad(Quad::new(kx, r[1] + 4.0, k, k, ca(0, 0.26)).radius(k / 2.0).soft(1.5));
        ui.quad(Quad::new(kx, r[1] + 3.0, k, k, mix(WHITE, ink_on(self.accent), p)).radius(k / 2.0));
        flip
    }

    /// A slider with its value at the end; `rainbow`: the track shows every hue and the knob the accent. The new value.
    #[allow(clippy::too_many_arguments)]
    pub fn slider(&self, ui: &mut Ui, id: u64, r: [f32; 4], frac: f32, step: f32, rainbow: bool) -> Option<f32> {
        let cy = r[1] + r[3] / 2.0;
        // The knob stays inside the track's ends.
        let k = 18.0;
        let track = [r[0] + k / 2.0, cy - 2.5, r[2] - k, 5.0];
        let out = ui.slider_state(id, track, frac, false, step);
        let v = out.unwrap_or(frac);
        let kx = track[0] + track[2] * v;
        if rainbow {
            // Six 60° bands, red to red.
            let bw = r[2] / 6.0;
            for i in 0..6 {
                let h = |d: f64| theme::hex(&super::hue_hex(i as f64 * 60.0 + d)).unwrap_or(WHITE);
                let q = Quad::new(r[0] + i as f32 * bw - 0.5, track[1], bw + 1.0, 5.0, WHITE).radius(if i == 0 || i == 5 { 2.5 } else { 0.0 });
                ui.quad(q.ramp(1.0, [0.0, 0.5, 1.0], [h(0.0), h(30.0), h(60.0)]));
            }
        } else {
            ui.quad(Quad::new(r[0], track[1], r[2], 5.0, self.off).radius(2.5));
            ui.quad(Quad::new(r[0], track[1], kx - r[0], 5.0, self.accent).radius(2.5));
        }
        ui.quad(Quad::new(kx - k / 2.0, cy - k / 2.0 + 1.5, k, k, ca(0x0A1428, 0.32)).radius(k / 2.0).soft(2.5));
        let (fill, edge) = if rainbow { (self.accent, 3.0) } else { (WHITE, 0.0) };
        ui.quad(Quad::new(kx - k / 2.0, cy - k / 2.0, k, k, fill).radius(k / 2.0).border(edge, WHITE));
        out.filter(|o| (o - frac).abs() > 1e-4)
    }

    /// A button's face (the caller asks `clicked`).
    pub fn button(&self, ui: &mut Ui, r: [f32; 4], label: &str, face: Face) -> bool {
        let hover = ui.hovered(r);
        let (fill, ink, weight) = match face {
            Face::Go => (if hover { mix(self.go, WHITE, 0.08) } else { self.go }, self.on_go, 600),
            Face::Plain => (if hover { self.ctl_hover } else { self.ctl }, self.ink, 500),
            // On a card in the control colour.
            Face::Raised => (if hover { self.ctl_hover } else { self.thumb }, self.ink, 500),
        };
        ui.quad(Quad::new(r[0], r[1], r[2], r[3], fill).radius(10.0));
        ui.label(label, 13.0, weight, r[0] + 4.0, r[2] - 8.0, r[1] + r[3] / 2.0, Align::Center, ink);
        ui.clicked(r)
    }

    /// A round button with an icon; `name` is what the screen reader says.
    pub fn round(&self, ui: &mut Ui, r: [f32; 4], name: &str, id: &str, size: f32, filled: bool) -> bool {
        let hover = ui.hovered(r);
        if filled || hover {
            ui.quad(Quad::new(r[0], r[1], r[2], r[3], if filled && hover { self.ctl_hover } else { self.ctl }).radius(r[3] / 2.0));
        }
        icon(ui, id, r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, size, if hover || filled { self.ink } else { self.muted });
        ui.name(name);
        ui.clicked(r)
    }

    /// Where the segments `labels` go in `w`: the rect of each from (0, 0), and the track's size. On more than one line
    /// when they do not fit; `full` spreads one line over the whole width.
    pub fn seg_layout(&self, ui: &mut Ui, labels: &[String], w: f32, full: bool) -> (Vec<[f32; 4]>, (f32, f32)) {
        const GAP: f32 = 2.0;
        let mut out: Vec<[f32; 4]> = Vec::with_capacity(labels.len());
        let (mut x, mut y, mut right) = (3.0f32, 3.0f32, 0.0f32);
        for l in labels {
            // Measured as when picked: the others do not move when the pick does.
            let bw = ui.measure(l, 13.0, 600).ceil() + 26.0;
            if x > 3.0 && x + bw + 3.0 > w {
                (x, y) = (3.0, y + SEG_H + GAP);
            }
            out.push([x, y, bw, SEG_H]);
            right = right.max(x + bw);
            x += bw + GAP;
        }
        let mut size = (right + 3.0, y + SEG_H + 3.0);
        if full && y == 3.0 && size.0 < w && !out.is_empty() {
            let add = (w - size.0) / out.len() as f32;
            for (i, b) in out.iter_mut().enumerate() {
                b[0] += add * i as f32;
                b[2] += add;
            }
            size.0 = w;
        }
        (out, size)
    }

    /// A choice of one: a track, the pick raised on it. The one clicked.
    pub fn seg(&self, ui: &mut Ui, at: (f32, f32), w: f32, labels: &[String], picked: Option<usize>, full: bool) -> Option<usize> {
        let (boxes, size) = self.seg_layout(ui, labels, w, full);
        ui.quad(Quad::new(at.0, at.1, size.0, size.1, self.ctl).radius(11.0));
        let mut hit = None;
        for (i, (b, l)) in boxes.iter().zip(labels).enumerate() {
            let r = [at.0 + b[0], at.1 + b[1], b[2], b[3]];
            let on = picked == Some(i);
            if on {
                self.thumb(ui, r);
            }
            let ink = if on || ui.hovered(r) { self.ink } else { self.muted };
            ui.label(l, 13.0, if on { 600 } else { 500 }, r[0], r[2], r[1] + r[3] / 2.0, Align::Center, ink);
            ui.choice(on);
            if ui.clicked(r) {
                hit = Some(i);
            }
        }
        hit
    }

    /// The picked segment.
    pub fn thumb(&self, ui: &mut Ui, r: [f32; 4]) {
        ui.quad(Quad::new(r[0], r[1] + 1.0, r[2], r[3], self.shadow).radius(8.0).soft(3.0));
        ui.quad(Quad::new(r[0], r[1], r[2], r[3], self.thumb).radius(8.0).border(1.0, self.thumb_edge));
    }

    /// A text field; `caret` = focused.
    pub fn field(&self, ui: &mut Ui, r: [f32; 4], text: &str, placeholder: &str, caret: Option<&mut Caret>) {
        let q = Quad::new(r[0], r[1], r[2], r[3], if caret.is_some() { self.sheet } else { self.ctl }).radius(10.0);
        ui.quad(if caret.is_some() { q.border(1.0, self.link) } else { q });
        ui.edit_line([r[0] + 11.0, r[1], r[2] - 22.0, r[3]], text, placeholder, caret, 13.0);
    }

    /// A theme's or tint's swatch in the cell `r` with its name under it. True on a click.
    pub fn cell(&self, ui: &mut Ui, r: [f32; 4], name: &str, on: bool) -> bool {
        if ui.hovered(r) {
            ui.quad(Quad::new(r[0], r[1], r[2], r[3], self.ctl).radius(12.0));
        }
        let ink = if on || ui.hovered(r) { self.ink } else { self.muted };
        ui.label(name, 12.0, if on { 600 } else { 400 }, r[0] - 3.0, r[2] + 6.0, r[1] + r[3] - 13.0, Align::Center, ink);
        ui.choice(on);
        ui.clicked(r)
    }

    /// The small sun or moon on the swatch that is the day's or the night's theme.
    pub fn badge(&self, ui: &mut Ui, x: f32, y: f32, id: &str) {
        self.raised(ui, [x, y, 18.0, 18.0], 9.0, self.sheet, 1.0, 2.5);
        icon(ui, id, x + 9.0, y + 9.0, 12.0, self.ink);
    }

    /// The hairline every swatch has, so a black or a white one still has an edge.
    pub fn edge(&self, a: f32) -> Rgba {
        with_alpha(self.ink, a)
    }
}

/// A switch's width and height.
pub const SWITCH: [f32; 2] = [42.0, 24.0];
pub const SEG_H: f32 = 28.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Face {
    Plain,
    Go,
    Raised,
}

pub fn icon(ui: &mut Ui, name: &str, cx: f32, cy: f32, size: f32, color: Rgba) {
    ui.loaded_mask(&lucide_key(name), [cx - size / 2.0, cy - size / 2.0, size, size], color);
}

/// The app's feather.
pub fn mark(ui: &mut Ui, r: [f32; 4]) {
    ui.loaded_icon(&brand::key(brand::MARK), r);
}

// ---------------------------------------------------------------- stones

/// The icon-array key of a stone's crop.
pub const STONE: &str = "stone:";

/// The middle of a theme's stone (a strip six times as long as it is high), its left half over its right one: one icon
/// layer, sharp enough for a swatch and for the preview's bar.
pub fn stone_mips(id: &str) -> Option<Vec<Vec<u8>>> {
    use image::imageops::{FilterType, crop_imm, overlay, resize};
    let img = image::load_from_memory(brand::stone_image(id)?).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let half = (3 * h).min(w / 2);
    let left = w / 2 - half;
    let mut out = image::RgbaImage::new(ICON_SIZE, ICON_SIZE);
    for k in 0..2 {
        let mut part = resize(&crop_imm(&img, left + k * half, 0, half, h).to_image(), ICON_SIZE, ICON_SIZE / 2, FilterType::Triangle);
        premultiply(&mut part);
        overlay(&mut out, &part, 0, i64::from(k * ICON_SIZE / 2));
    }
    Some(layer_mips(out))
}

/// The themes whose picture is a stone (Pure OLED Black is a plain black here: its bar is).
fn has_stone(id: &str) -> bool {
    id != "black" && brand::stone_image(id).is_some()
}

/// The stone of `id` over what is in `r`; `long`: the whole strip (a bar), else a piece of its middle (a swatch).
fn stone(ui: &mut Ui, id: &str, r: [f32; 4], radius: f32, long: bool) {
    let Some(layer) = ui.icon_layer(&format!("{STONE}{id}")) else { return };
    let paint = |ui: &mut Ui, uv: [f32; 4]| {
        let mut q = Quad::new(r[0], r[1], r[2], r[3], [0.0; 4]).radius(radius).icon(layer);
        q.uv = uv;
        ui.quad(q);
    };
    // Kept off the line between the two halves, which filtering would mix.
    let (a, b) = (0.02, 0.48);
    if long {
        // Two halves of one rounded bar, each cut at the middle.
        let mid = (r[0] + r[2] / 2.0).round();
        ui.clipped([r[0] - 2.0, r[1], mid - r[0] + 2.0, r[3]], |ui| paint(ui, [0.0, a, 2.0, b]));
        ui.clipped([mid, r[1], r[0] + r[2] - mid + 2.0, r[3]], |ui| paint(ui, [-1.0, a + 0.5, 1.0, b + 0.5]));
    } else {
        // As wide as the strip is at this height, at most half of it.
        let w = (r[2] / r[3] / 3.0).min(1.0);
        paint(ui, [0.5 - w / 2.0, a, 0.5 + w / 2.0, b]);
    }
}

/// A theme's swatch.
pub fn swatch(ui: &mut Ui, k: &Skin, id: &str, r: [f32; 4], radius: f32) {
    let ramp = |a, b, z| Quad::new(r[0], r[1], r[2], r[3], WHITE).radius(radius).ramp(2.0, [0.0, 0.55, 1.0], [a, b, z]);
    let rim = ca(0xFFFFFF, 0.55);
    match id {
        "liquid-glass" => {
            ui.quad(ramp(c(0x7CC2F8), c(0x4A8FE0), c(0x8E8BE8)));
            stone(ui, id, r, radius, true);
            ui.quad(Quad::new(r[0], r[1], r[2], r[3], [0.0; 4]).radius(radius).border(1.0, rim));
        }
        "matte-glass" => ui.quad(ramp(c(0x8FA9C4), c(0x6D86A6), c(0x8685B0)).border(1.0, rim)),
        "transparent" => {
            // The usual checkerboard; the squares in the corners would stick out of them.
            ui.quad(Quad::new(r[0], r[1], r[2], r[3], ca(0x808EA0, 0.16)).radius(radius));
            let n = 4;
            let s = r[3] / n as f32;
            let cols = (r[2] / s).floor() as usize;
            let left = r[0] + (r[2] - cols as f32 * s) / 2.0;
            for y in 0..n {
                for x in (y % 2..cols).step_by(2) {
                    if (y == 0 || y == n - 1) && (x == 0 || x == cols - 1) {
                        continue;
                    }
                    ui.quad(Quad::new(left + x as f32 * s, r[1] + y as f32 * s, s, s, ca(0x808EA0, 0.24)));
                }
            }
            ui.quad(Quad::new(r[0], r[1], r[2], r[3], [0.0; 4]).radius(radius).border(1.0, if k.dark { rim } else { k.edge(0.1) }));
        }
        _ => {
            let [a, b, d, _] = theme::theme(id, "").surface;
            ui.quad(Quad::new(r[0], r[1], r[2], r[3], [a, b, d, 1.0]).radius(radius));
            if has_stone(id) {
                stone(ui, id, r, radius, false);
            }
            ui.quad(Quad::new(r[0], r[1], r[2], r[3], [0.0; 4]).radius(radius).border(1.0, k.edge(0.14)));
        }
    }
}

/// A glass tint's swatch.
pub fn tint(ui: &mut Ui, k: &Skin, id: &str, r: [f32; 4], radius: f32) {
    let to = |c: [f32; 3]| [c[0], c[1], c[2], 1.0];
    let colors = theme::tint_palette(id).map_or([WHITE, c(0xEBF2FA), c(0xD8E6F4)], |p| [to(p[2]), to(p[0]), to(p[1])]);
    ui.quad(Quad::new(r[0], r[1], r[2], r[3], WHITE).radius(radius).ramp(2.0, [0.0, 0.5, 1.0], colors).border(1.0, k.edge(0.14)));
}

// ---------------------------------------------------------------- the preview

/// App tiles of the preview.
const APPS: [(u32, u32); 6] = [(0x2FD6E8, 0x3AA0F5), (0x3B8DF0, 0x3148CF), (0xFFFFFF, 0xD6E4F2), (0x2E9BF7, 0x0A66F0), (0xFFB65C, 0xF0743A), (0x7C6CF0, 0x5A3FD0)];

fn app(ui: &mut Ui, i: usize, r: [f32; 4], a: f32) {
    let (from, to) = (c(APPS[i].0), c(APPS[i].1));
    ui.quad(Quad::new(r[0], r[1], r[2], r[3], WHITE).radius(r[3] * 0.27).ramp(2.0, [0.0, 0.5, 1.0], [from, mix(from, to, 0.5), to]).opacity(a));
}

/// A bar's body in theme `id`, with the settings' frost, tint and outline.
fn body(ui: &mut Ui, id: &str, s: &Settings, r: [f32; 4], radius: f32) {
    let flat = |fill| Quad::new(r[0], r[1], r[2], r[3], fill).radius(radius);
    if id == "transparent" {
        return ui.quad(flat([0.0; 4]).border(1.0, ca(0xFFFFFF, 0.45)));
    }
    ui.quad(Quad::new(r[0] + 2.0, r[1] + 5.0, r[2] - 4.0, r[3], ca(0, 0.26)).radius(radius).soft(6.0));
    let outline = |a: f32| if s.bar_outline { ca(0xFFFFFF, a) } else { [0.0; 4] };
    if matches!(id, "liquid-glass" | "matte-glass") {
        let a = s.glass_frost_level as f32 * 0.45;
        ui.quad(flat(if id == "matte-glass" { ca(0x283042, 0.34 + a) } else { ca(0xE1EEFF, 0.1 + a) }));
        if let Some([p, ..]) = theme::tint_palette(&s.glass_tint) {
            ui.quad(flat([p[0], p[1], p[2], 0.42]));
        }
        if id == "liquid-glass" {
            stone(ui, id, r, radius, true);
        }
        return ui.quad(flat([0.0; 4]).border(1.0, outline(0.5)));
    }
    let [x, y, z, _] = theme::theme(id, "").surface;
    ui.quad(flat([x, y, z, 1.0]));
    if has_stone(id) {
        stone(ui, id, r, radius, true);
    }
    ui.quad(flat([0.0; 4]).border(1.0, outline(0.16)));
}

/// A sky with the bar on it as these settings make it look: `night`, in theme `id`, with `label` and its name at the top
/// left (None: the name alone).
#[allow(clippy::too_many_arguments)]
pub fn sky(ui: &mut Ui, r: [f32; 4], lang: Lang, s: &Settings, id: &str, night: bool, label: Option<&str>, name: &str) {
    const R: f32 = 16.0;
    let (top, bottom) = if night { (c(0x1C2450), c(0x5C5C98)) } else { (c(0x5FB0F5), c(0xCBE8FF)) };
    ui.quad(Quad::new(r[0], r[1], r[2], r[3], WHITE).radius(R).ramp(0.0, [0.0, 0.5, 1.0], [top, mix(top, bottom, 0.5), bottom]));
    ui.clipped(r, |ui| {
        let right = r[0] + r[2];
        let disc = |x: f32, y: f32, d: f32, fill| Quad::new(x, y, d, d, fill).radius(d / 2.0);
        let glow = |cx: f32, cy: f32, d: f32, fill| disc(cx - d / 2.0, cy - d / 2.0, d, fill).radial_sheen([0.5, 0.5], 0.5);
        if night {
            for (x, y) in [(0.09, 58.0), (0.33, 40.0), (0.54, 66.0), (0.74, 30.0), (0.945, 74.0)] {
                ui.quad(disc(r[0] + r[2] * x, r[1] + y, 3.0, ca(0xFFFFFF, 0.8)));
            }
            ui.quad(glow(right - 47.0, r[1] + 33.0, 90.0, ca(0xF4EFD8, 0.55)));
            ui.quad(disc(right - 34.0 - 26.0, r[1] + 20.0, 26.0, c(0xF4EFD8)));
        } else {
            ui.quad(glow(right - 51.0, r[1] + 33.0, 130.0, ca(0xFFF6D0, 0.95)));
            ui.quad(disc(right - 36.0 - 30.0, r[1] + 18.0, 30.0, c(0xFFF3C4)));
            ui.quad(Quad::new(r[0] + r[2] * 0.12, r[1] + 52.0, 104.0, 20.0, ca(0xFFFFFF, 0.75)).radius(10.0).soft(10.0));
            ui.quad(Quad::new(right - r[2] * 0.2 - 120.0, r[1] + 66.0, 120.0, 18.0, ca(0xFFFFFF, 0.6)).radius(9.0).soft(11.0));
        }
    });
    let ink = if night { WHITE } else { c(0x0D2B4A) };
    let cy = r[1] + 20.0;
    let mut x = r[0] + 14.0;
    if let Some(l) = label {
        icon(ui, if night { "moon" } else { "sun" }, x + 7.5, cy, 15.0, ink);
        x += 21.0;
        x += ui.label(l, 12.5, 600, x, r[2] / 3.0, cy, Align::Start, ink) + 6.0;
    }
    ui.label(name, 12.5, 500, x, (r[0] + r[2] - 70.0 - x).max(0.0), cy, Align::Start, ink);
    bar(ui, r, lang, s, id, night, label.is_some());
}

fn bar(ui: &mut Ui, sky: [f32; 4], lang: Lang, s: &Settings, id: &str, night: bool, half: bool) {
    let h = ((s.dock_content_height() * 0.86 + s.dock_extra_height() * 0.5) as f32).min(76.0);
    let look = theme::theme(id, "");
    // On the day's sky the glass has dark ink, like the real bar on a bright desktop.
    let own = if !night && id == "liquid-glass" { c(0x16202D) } else { look.text };
    let ink = theme::hex(&s.bar_text).unwrap_or(own);
    let date = Local::now().date_naive();
    let at = date.and_time(NaiveTime::from_hms_opt(if night { 22 } else { 10 }, if night { 8 } else { 24 }, 0).unwrap_or_default());
    let time = if s.show_seconds { format::time_with_seconds(lang, &s.time_format, &at) } else { format::time(lang, &s.time_format, &at) };
    let day = format::ordered_date(&s.date_format, date).unwrap_or_else(|| format::month_day(lang, date));
    let tw = ui.measure(&time, 12.0, 600).max(ui.measure(&day, 10.0, 500)).ceil();
    let (mark_w, tile, gap) = (h * 0.62, h * 0.56, 6.0);
    // A narrow window leaves the clock out rather than running off the picture.
    let mut apps = if half { 4 } else { 6 };
    // The open apps past their divider: the last half of the icons.
    let split = |apps: usize| if s.split_open_apps && apps > 1 { apps - apps / 2 } else { apps };
    let width = |apps: usize, clock: bool| 22.0 + mark_w + gap + 7.0 + apps as f32 * (tile + gap) + if split(apps) < apps { gap + 7.0 } else { 0.0 } + if clock { gap + 7.0 + tw } else { 0.0 };
    let clock = width(3, true) <= sky[2] - 16.0;
    while apps > 1 && width(apps, clock) > sky[2] - 16.0 {
        apps -= 1;
    }
    let w = width(apps, clock);
    let r = [(sky[0] + (sky[2] - w) / 2.0).round(), sky[1] + sky[3] - 16.0 - h, w, h];
    let cy = r[1] + h / 2.0;
    let chip = |ui: &mut Ui, x: f32, w: f32| ui.quad(Quad::new(x, r[1] + h * 0.14, w, h * 0.72, ca(0x141C2C, 0.38)).radius(9.0));
    if !s.clear_mode {
        body(ui, id, s, r, (s.dock_radius as f32 * 0.86).min(h / 2.0));
    }
    let sep = |ui: &mut Ui, x: f32| ui.quad(Quad::new(x + 3.0, cy - h * 0.23, 1.0, h * 0.46, with_alpha(ink, 0.28)));
    let mut x = r[0] + 11.0;
    if s.clear_mode {
        chip(ui, x - 3.0, mark_w + 6.0);
    }
    mark(ui, [x, cy - mark_w / 2.0, mark_w, mark_w]);
    x += mark_w + gap;
    if !s.clear_mode {
        sep(ui, x);
    }
    x += 7.0 + gap;
    let first_open = split(apps);
    for i in 0..apps {
        let (open, minimized) = if first_open < apps { (i >= first_open, i > first_open && i + 1 == apps) } else { (i < 2, i > 2) };
        if i == first_open {
            sep(ui, x);
            x += 7.0 + gap;
        }
        let dim = if minimized && s.dim_minimized { s.minimized_opacity as f32 } else { 1.0 };
        app(ui, i, [x, cy - tile / 2.0, tile, tile], dim);
        if open {
            ui.quad(Quad::new(x + tile / 2.0 - 2.0, (cy + tile / 2.0 + 2.0).min(r[1] + h - 5.0), 4.0, 4.0, theme::hex(&s.accent).unwrap_or(WHITE)).radius(2.0));
        }
        x += tile + gap;
    }
    if clock {
        if !s.clear_mode {
            sep(ui, x);
        } else {
            chip(ui, x + 5.0, tw + 16.0);
        }
        x += 7.0 + gap;
        let ink = if s.clear_mode && s.bar_text.is_empty() { WHITE } else { ink };
        // Too low a bar for two lines has the time alone, as the real one does.
        let two = h >= 32.0;
        ui.label_ltr(&time, 12.0, 600, x, tw, if two { cy - 6.5 } else { cy }, Align::End, ink);
        if two {
            ui.label_ltr(&day, 10.0, 500, x, tw, cy + 7.5, Align::End, with_alpha(ink, 0.8));
        }
    }
}

/// A recipe's picture: a small sky with its bar, `n` apps on it, at the top or the bottom.
pub fn mini(ui: &mut Ui, r: [f32; 4], id: &str, n: usize, top: bool) {
    let (a, b) = (c(0x6DB6F4), c(0xCBE8FF));
    ui.quad(Quad::new(r[0], r[1], r[2], r[3], WHITE).radius(9.0).ramp(0.0, [0.0, 0.5, 1.0], [a, mix(a, b, 0.5), b]));
    let (h, tile, gap) = (20.0, 11.0, 3.0);
    let w = 12.0 + n as f32 * (tile + gap) - gap;
    let bar = [r[0] + (r[2] - w) / 2.0, if top { r[1] + 8.0 } else { r[1] + r[3] - 8.0 - h }, w, h];
    if matches!(id, "liquid-glass" | "matte-glass") {
        ui.quad(Quad::new(bar[0], bar[1], w, h, ca(0xFFFFFF, 0.38)).radius(7.0).border(1.0, ca(0xFFFFFF, 0.7)));
    } else {
        body(ui, id, &Settings::default(), bar, 7.0);
    }
    for i in 0..n {
        app(ui, i % APPS.len(), [bar[0] + 6.0 + i as f32 * (tile + gap), bar[1] + (h - tile) / 2.0, tile, tile], 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG contrast of two opaque colours.
    fn contrast(a: Rgba, b: Rgba) -> f32 {
        let lum = |c: Rgba| {
            let l = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * l(c[0]) + 0.7152 * l(c[1]) + 0.0722 * l(c[2])
        };
        let (x, y) = (lum(a).max(lum(b)), lum(a).min(lum(b)));
        (x + 0.05) / (y + 0.05)
    }

    #[test]
    fn text_reads_on_both_looks_and_neither_is_black() {
        for dark in [false, true] {
            let k = skin(dark, "#0A84FF");
            for bg in [k.sheet, k.ctl, k.win[0], k.win[1]] {
                assert!(contrast(k.ink, bg) >= 7.0, "ink on {bg:?}, dark {dark}: {}", contrast(k.ink, bg));
                assert!(contrast(k.muted, bg) >= 4.5, "muted on {bg:?}, dark {dark}: {}", contrast(k.muted, bg));
            }
            assert!(contrast(k.link, k.sheet) >= 4.5 && contrast(k.on_go, k.go) >= 4.0, "dark {dark}");
            assert!(k.sheet[2] > 0.25, "the dark look is a blue dusk, not black");
        }
        // A yellow accent gets dark text.
        assert!(contrast(skin(true, "#FFD60A").on_go, skin(true, "#FFD60A").go) > 7.0);
    }

    #[test]
    fn every_stone_has_its_crop() {
        for id in super::super::THEMES {
            let mips = stone_mips(id);
            assert_eq!(mips.is_some(), brand::stone_image(id).is_some(), "{id}");
            if let Some(m) = mips {
                assert_eq!(m.len(), lucent_render::ICON_MIPS as usize);
                assert!(m.iter().enumerate().all(|(k, v)| v.len() == ((ICON_SIZE >> k).max(1) as usize).pow(2) * 4), "{id}");
            }
        }
    }
}
