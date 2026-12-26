//! A glass card in a window of its own: each toast, the widget picker. One rounded glass shape over
//! a flat frosted frame of the theme surface (no screen capture: nothing runs while it rests), its own winit window
//! and renderer on the docks' GPU, and the widgets' immediate-mode `Ui` for its content.
//!
//! The window is the card plus `PAD` on every side (the glass edge and shadow); its region is the card's rounded
//! rect, so a click beside the card reaches the window under it. Styles follow the dock's (`overlay::prepare`):
//! never activated by a click, out of Alt+Tab, excluded from screen capture while the docks' live glass runs (it must
//! not see it).

use std::sync::Arc;

use lucent_core::i18n::Lang;
use lucent_core::storage::settings::Settings;
use lucent_render::{GlassDraw, GlassRenderer, Gpu, Hover, Look, frost_preset};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, RECT};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowLevel};

use crate::dock::{Button, PAD};
use crate::overlay;
use crate::ui::icons::{Layers, Pictures};
use crate::ui::paint::Painter;
use crate::ui::theme::{Size, Theme};
use crate::widgets::data::Data;
use crate::widgets::ui::{Input, KeyIn, Ui};
use crate::widgets::{Act, CxParts};
use crate::window_drag::{self, WindowDrag};

/// What one frame of a panel's content asked for.
#[derive(Default)]
pub struct Frame {
    pub acts: Vec<Act>,
    /// Still animating: draw again now.
    pub moving: bool,
    /// Draw again in that many seconds.
    pub wake: Option<f32>,
    pub icons: Vec<String>,
    pub pictures: Vec<(String, String)>,
    /// What the frame showed, for screen readers.
    pub a11y: Vec<crate::widgets::ui::A11y>,
}

/// The dock-wide inputs a panel paints with.
pub struct Style<'a> {
    pub settings: &'a Settings,
    pub theme: &'a Theme,
    pub size: &'a Size,
    pub lang: Lang,
}

pub struct Panel {
    pub window: Arc<Window>,
    pub hwnd: HWND,
    renderer: GlassRenderer,
    /// The card, CSS px.
    pub card: (f32, f32),
    pub radius: f32,
    /// Card top-left on screen, physical px.
    pub pos: (i32, i32),
    pub scale: f64,
    pub shown: bool,
    topmost: bool,
    pub input: Input,
    pub icons: Layers,
    pub pictures: Pictures,
    /// Enter / exit motion: the glass scales about the card centre, the content fades.
    pub zoom: f32,
    pub alpha: f32,
    last_scene: Option<(GlassDraw, u64)>,
    dirty: bool,
    region: (i32, i32, i32, i32),
    /// How opaque its glass is (1 = solid).
    pub opacity: f32,
    /// The widget instance its content reads notes and per-instance data for (`panel` for the built-in cards).
    pub instance: String,
    drag: Option<WindowDrag>,
}

impl Panel {
    /// A hidden panel with its card's top-left at `pos` (screen px).
    pub fn new(event_loop: &ActiveEventLoop, gpus: &mut Vec<Gpu>, pos: (i32, i32), card: (f32, f32), radius: f32, lang: Lang, class: &str, exclude: bool) -> Result<Panel, String> {
        let attrs = Window::default_attributes()
            .with_title("Airybar")
            .with_transparent(true)
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_visible(false)
            .with_active(false)
            .with_position(PhysicalPosition::new(pos.0, pos.1))
            .with_inner_size(PhysicalSize::new(64u32, 64u32));
        use winit::platform::windows::WindowAttributesExtWindows;
        let attrs = attrs.with_no_redirection_bitmap(true).with_skip_taskbar(true).with_undecorated_shadow(false).with_drag_and_drop(false).with_class_name(class);
        let window = Arc::new(event_loop.create_window(attrs).map_err(|e| format!("create_window: {e}"))?);
        // Chinese / Japanese / Korean input methods hand their text over as IME commits (`Ime::Commit`).
        // shortcut: the candidate list opens at the window's corner; call set_ime_cursor_area if users ask for it at the caret.
        window.set_ime_allowed(true);
        let RawWindowHandle::Win32(handle) = window.window_handle().map_err(|e| e.to_string())?.as_raw() else {
            return Err("not a Win32 window".into());
        };
        let hwnd = HWND(handle.hwnd.get() as *mut core::ffi::c_void);
        overlay::prepare(hwnd, exclude);
        overlay::set_click_through(hwnd, false);
        let instance = gpus.first().map(|g| g.instance.clone()).unwrap_or_else(lucent_render::instance);
        let surface = instance.create_surface(window.clone()).map_err(|e| format!("create_surface: {e}"))?;
        // The GPU that drives the panel's own monitor, as for the bars: no copy from one card to the other at each present.
        let scanout = lucent_core::graphics::dxgi_capture::adapter_ids_for(&RECT { left: pos.0, top: pos.1, right: pos.0 + 1, bottom: pos.1 + 1 });
        let gpu = match gpus.iter().find(|g| g.serves(scanout, &surface)) {
            Some(g) => g.clone(),
            None => {
                let g = Gpu::new(&instance, &surface, scanout)?;
                gpus.push(g.clone());
                g
            }
        };
        let renderer = GlassRenderer::new(&gpu, surface, 64, 64, lang.code())?;
        let mut panel = Panel {
            scale: window.scale_factor(),
            window,
            hwnd,
            renderer,
            card,
            radius,
            pos,
            shown: false,
            topmost: true,
            input: Input::default(),
            icons: Layers::default(),
            pictures: Pictures::default(),
            zoom: 1.0,
            alpha: 1.0,
            last_scene: None,
            dirty: true,
            region: (0, 0, 0, 0),
            opacity: 1.0,
            instance: "panel".into(),
            drag: None,
        };
        panel.place(pos);
        Ok(panel)
    }

    /// The window rect for the card at `pos` at the current scale.
    fn window_rect(&self, pos: (i32, i32)) -> RECT {
        self.window_rect_at(pos, self.scale)
    }

    fn window_rect_at(&self, pos: (i32, i32), s: f64) -> RECT {
        let pad = (PAD as f64 * s).round() as i32;
        let (w, h) = ((self.card.0 as f64 * s).round() as i32, (self.card.1 as f64 * s).round() as i32);
        RECT { left: pos.0 - pad, top: pos.1 - pad, right: pos.0 + w + pad, bottom: pos.1 + h + pad }
    }

    /// Move the card's top-left to `pos` (screen px); the size follows `card` and the monitor's scale.
    pub fn place(&mut self, pos: (i32, i32)) {
        self.pos = pos;
        let r = self.window_rect(pos);
        overlay::place(self.hwnd, r);
        let (w, h) = ((r.right - r.left) as u32, (r.bottom - r.top) as u32);
        self.renderer.resize(w, h);
        // The flat frame the glass refracts: nothing to capture, nothing to refresh.
        if !self.renderer.has_frame() {
            self.renderer.upload(32, 16, &[0x20u8, 0x20, 0x20, 0xFF].repeat(32 * 16));
        }
        self.sync_region();
        self.dirty = true;
    }

    /// The card on screen, physical px.
    pub fn card_screen(&self) -> RECT {
        let s = self.scale;
        let (w, h) = ((self.card.0 as f64 * s).round() as i32, (self.card.1 as f64 * s).round() as i32);
        RECT { left: self.pos.0, top: self.pos.1, right: self.pos.0 + w, bottom: self.pos.1 + h }
    }

    /// Resize the card (CSS px), keeping its top-left.
    pub fn resize(&mut self, card: (f32, f32)) {
        if card != self.card {
            self.card = card;
            self.place(self.pos);
        }
    }

    /// The window moved itself (a drag) or changed monitor: follow it.
    pub fn moved(&mut self, window_pos: (i32, i32)) {
        // First, so `pad` is measured at the scale the window has now.
        let s = self.window.scale_factor();
        let dpi_changed = (s - self.scale).abs() > 1e-6;
        self.scale = s;
        let pad = (PAD as f64 * s).round() as i32;
        self.pos = (window_pos.0 + pad, window_pos.1 + pad);
        if dpi_changed {
            self.place(self.pos);
        }
    }

    /// The press just received holds the window by that spot: it follows the mouse until the button is released
    /// (`dragged` gets the events that come next).
    pub fn start_drag(&mut self) {
        window_drag::capture(self.hwnd);
        self.drag = Some(WindowDrag::new(window_drag::message_cursor(), self.pos, self.scale));
    }

    /// Whether `event` belongs to the move under way, and is not for the content.
    pub fn dragged(&mut self, event: &WindowEvent, key: Option<&KeyIn>) -> bool {
        let Some(d) = self.drag else { return false };
        match event {
            WindowEvent::CursorMoved { .. } => {
                // Another window took the mouse (Alt+Tab, a prompt): the release may never come here.
                if !window_drag::has_capture(self.hwnd) {
                    self.drag = None;
                    return false;
                }
                if let Some(c) = overlay::cursor() {
                    let was = (self.pos, self.scale);
                    self.follow(d, c);
                    if was != (self.pos, self.scale) {
                        let r = self.window_rect(self.pos);
                        window_drag::retell(self.hwnd, (r.left, r.top), c);
                    }
                }
                true
            }
            WindowEvent::MouseInput { button: MouseButton::Left, state, .. } => {
                self.drag = None;
                // The last spot: the button can come up before the last move is handled.
                if *state == ElementState::Released && !d.over {
                    let c = window_drag::message_cursor();
                    self.follow(d, c);
                    let r = self.card_screen();
                    let edge = RECT { bottom: r.top + 1, ..r };
                    self.go((window_drag::let_go(self.pos, overlay::any_screen_shows(edge), overlay::work_top(c)), self.scale));
                }
                *state == ElementState::Released
            }
            // Escape puts it back, as in Windows' own move.
            WindowEvent::KeyboardInput { .. } => {
                if matches!(key, Some(KeyIn::Escape)) && !d.over {
                    self.drag = Some(WindowDrag { over: true, ..d });
                    self.go(d.from);
                }
                true
            }
            _ => false,
        }
    }

    fn follow(&mut self, d: WindowDrag, cursor: (i32, i32)) {
        if !d.over {
            let to = window_drag::follow(cursor, d.grab, self.pos, self.scale, |p, s| self.window_rect_at(p, s), overlay::scale_of);
            self.go(to);
        }
    }

    fn go(&mut self, (pos, scale): ((i32, i32), f64)) {
        if scale != self.scale {
            self.scale = scale;
            self.place(pos);
            self.redraw();
        } else if pos != self.pos {
            self.pos = pos;
            let r = self.window_rect(pos);
            overlay::move_to(self.hwnd, r.left, r.top);
        }
    }

    /// Clicks beside the card go through: the window's region is the card's rounded rect.
    fn sync_region(&mut self) {
        use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};
        let s = self.scale;
        let pad = (PAD as f64 * s).round() as i32;
        let (w, h) = ((self.card.0 as f64 * s).round() as i32, (self.card.1 as f64 * s).round() as i32);
        let d = (2.0 * self.radius as f64 * s).round() as i32;
        if self.region == (pad, w, h, d) {
            return;
        }
        self.region = (pad, w, h, d);
        unsafe {
            // A GDI region is aliased and its round corners are coarse: grow it 6 px so it never cuts the shader's
            // anti-aliased rim (2 px left pixel steps on the corners).
            let g = (6.0 * s).ceil() as i32;
            let rgn = CreateRoundRectRgn(pad - g, pad - g, pad + w + 1 + g, pad + h + 1 + g, d + 2 * g, d + 2 * g);
            // The window owns the region from here on; freed here only when Windows refuses it.
            if SetWindowRgn(self.hwnd, Some(rgn), true) == 0 {
                let _ = DeleteObject(rgn.into());
            }
        }
    }

    pub fn show(&mut self) {
        if !self.shown {
            self.shown = true;
            if self.topmost {
                overlay::show_float(self.hwnd);
            } else {
                overlay::show_at_level(self.hwnd, false);
            }
            self.dirty = true;
            self.window.request_redraw();
        }
    }

    pub fn set_topmost(&mut self, topmost: bool) {
        if self.topmost != topmost {
            self.topmost = topmost;
            overlay::set_topmost(self.hwnd, topmost);
        }
    }

    pub fn hide(&mut self) {
        if self.shown {
            self.shown = false;
            overlay::hide(self.hwnd);
            self.input = Input::default();
            self.drag = None;
        }
    }

    pub fn redraw(&self) {
        if self.shown {
            self.window.request_redraw();
        }
    }

    /// The UI language changed: its CJK font fallback follows.
    pub fn set_locale(&mut self, lang: Lang) {
        self.renderer.set_locale(lang.code());
        self.dirty = true;
        self.redraw();
    }

    pub fn set_icon(&mut self, key: &str, mips: &[Vec<u8>]) {
        let layer = self.icons.assign(key);
        self.renderer.set_icon(layer, mips);
        self.dirty = true;
    }

    pub fn set_picture(&mut self, key: &str, mips: &[Vec<u8>], uv: [f32; 4]) {
        let layer = self.pictures.assign(key, uv);
        self.renderer.set_picture(layer, mips);
        self.dirty = true;
    }

    /// Pointer, wheel and keys for this window. True when the content should be drawn again.
    pub fn window_event(&mut self, event: &WindowEvent, key: Option<KeyIn>) -> bool {
        let s = self.scale as f32;
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.input.cursor = (position.x as f32 / s, position.y as f32 / s);
                true
            }
            WindowEvent::CursorLeft { .. } => {
                if !self.input.down {
                    self.input.cursor = (-1.0e4, -1.0e4);
                }
                true
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let b = match button {
                    MouseButton::Left => Button::Left,
                    MouseButton::Right => Button::Right,
                    _ => return false,
                };
                let p = self.input.cursor;
                match state {
                    ElementState::Pressed => self.input.pointer_down(b, p),
                    ElementState::Released => self.input.pointer_up(b, p),
                }
                true
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.input.wheel += match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                true
            }
            WindowEvent::Ime(winit::event::Ime::Commit(text)) => {
                self.input.keys.push(KeyIn::Text(text.clone()));
                true
            }
            WindowEvent::KeyboardInput { .. } => match key {
                Some(k) => {
                    self.input.keys.push(k);
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    /// The card's rect inside the window, CSS px.
    pub fn card_rect(&self) -> [f32; 4] {
        [PAD, PAD, self.card.0, self.card.1]
    }

    /// Paint the content with `f` (it gets the card rect) and present it when anything changed.
    pub fn draw(&mut self, style: &Style, data: &Data, f: impl FnOnce(&mut Ui, [f32; 4])) -> Frame {
        let s = self.scale as f32;
        let win = (self.card.0 + 2.0 * PAD, self.card.1 + 2.0 * PAD);
        let mut p = Painter::new(s, win);
        let card = self.card_rect();
        // Controls inside the card are concentric with it (`concentric(radius, padding)`).
        let parts = CxParts {
            settings: style.settings,
            theme: style.theme,
            size: style.size,
            lang: style.lang,
            now: chrono::Local::now(),
            card_radius: (self.radius - 8.0).max(6.0),
            icons: &self.icons,
            pictures: &self.pictures,
        };
        let cx = parts.cx(data, &self.instance);
        let mut out = Frame::default();
        let over;
        {
            let mut ui = Ui::new(&mut p, self.renderer.text(), &mut self.input, &mut out.acts, &cx, self.alpha);
            f(&mut ui, card);
            // Keyboard focus ring (Tab), in the accent, 3 px outside the control.
            if let (Some(_), Some(k)) = (ui.input.kb_focus, ui.kb_rect()) {
                let a = ui.t().accent;
                let rad = (k[3].min(k[2]) / 2.0).min(12.0) + 3.0;
                ui.quad(lucent_render::Quad::new(k[0] - 3.0, k[1] - 3.0, k[2] + 6.0, k[3] + 6.0, [0.0; 4]).radius(rad).border(2.0, a));
            }
            ui.input.kb_total = ui.kb_count();
            out.a11y = ui.take_a11y();
            out.moving = ui.moving;
            over = ui.over;
            out.wake = if ui.input.acted() { Some(0.0) } else { ui.wake };
            out.icons = std::mem::take(&mut ui.icons);
            out.pictures = std::mem::take(&mut ui.pictures);
        }
        self.input.end_frame();
        out.icons.retain(|k| self.icons.peek(k).is_none() && self.icons.should_load(k));
        out.pictures.retain(|(k, src)| !src.is_empty() && self.pictures.layers.peek(k).is_none() && self.pictures.layers.should_load(k));
        let mut look = self.look(style);
        look.radius *= self.zoom;
        let (fw, fh) = (win.0 * s, win.1 * s);
        let (vw, vh) = (fw * self.zoom, fh * self.zoom);
        let viewport = [(fw - vw) / 2.0, (fh - vh) / 2.0, vw, vh];
        let glass = GlassDraw { look, hover: Hover::default(), viewport, inner: [0.0, 0.0, 32.0, 16.0] };
        if self.shown {
            let scene = (glass, crate::content_hash(&p.quads, &p.texts));
            if self.dirty || self.last_scene.as_ref() != Some(&scene) {
                self.window.pre_present_notify();
                self.dirty = !self.renderer.render(&glass, &[], &p.quads, &p.texts, over.unwrap_or((p.quads.len(), p.texts.len())));
                if !self.dirty {
                    self.last_scene = Some(scene);
                }
            }
        }
        out
    }

    /// The dock's frosted fallback look (« Verre dépoli »): the theme surface, blurred, with the glass rim.
    fn look(&self, style: &Style) -> Look {
        let t = style.theme;
        let f = frost_preset(&t.id, style.settings.glass_frost_level as f32);
        let frost = lucent_render::Frost { refraction: f.refraction * style.settings.glass_refraction as f32, pure: 1.0, ..f };
        Look {
            frost,
            radius: self.radius,
            pad: PAD,
            dpr: self.scale as f32,
            lum: 0.0,
            body: [t.surface[0], t.surface[1], t.surface[2]],
            bulge: 0.0,
            edge_dir: 1.0,
            ambient: [[1.0; 3]; 3],
            ambient_mix: 0.0,
            tint_fill: 0.0,
            opacity: self.opacity,
            hollow: false,
            blob: [0.0; 4],
            blob_ext: 0.0,
            reach: 0.0,
        }
    }
}
