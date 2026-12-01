//! The window: effect buttons, colours, speed, direction, brightness and a live
//! preview of the nine LEDs laid out like the controller.

use crate::device::{self, ApplyReport, SimController};
use crate::protocol::*;
use macroquad::prelude::*;
use std::sync::mpsc::{channel, Receiver};

pub enum RunMode {
    Normal,
    Screenshot(String),
    SelfTest(String),
}

const W: f32 = 1280.0;
const H: f32 = 800.0;

const BG: Color = Color::new(0.07, 0.075, 0.09, 1.0);
const PANEL: Color = Color::new(0.12, 0.125, 0.15, 1.0);
const BTN: Color = Color::new(0.18, 0.19, 0.23, 1.0);
const BTN_HOT: Color = Color::new(0.24, 0.25, 0.30, 1.0);
const ACCENT: Color = Color::new(0.86, 0.12, 0.18, 1.0);
const TEXT: Color = Color::new(0.93, 0.94, 0.96, 1.0);
const DIM: Color = Color::new(0.55, 0.57, 0.62, 1.0);

/// What the mouse/touch and keys did this frame (real or scripted).
#[derive(Clone, Copy, Default)]
pub struct Input {
    pub mx: f32,
    pub my: f32,
    pub pressed: bool,
    pub down: bool,
    pub next: bool,
    pub prev: bool,
    pub enter: bool,
}

impl Input {
    fn read(v: &View) -> Input {
        let (x, y) = mouse_position();
        let (mx, my) = v.to_logical(x, y);
        Input {
            mx,
            my,
            pressed: is_mouse_button_pressed(MouseButton::Left),
            down: is_mouse_button_down(MouseButton::Left),
            next: is_key_pressed(KeyCode::Tab)
                || is_key_pressed(KeyCode::Down)
                || is_key_pressed(KeyCode::Right),
            prev: is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::Left),
            enter: is_key_pressed(KeyCode::Enter)
                || is_key_pressed(KeyCode::KpEnter)
                || is_key_pressed(KeyCode::Space),
        }
    }
}

/// Logical 1280x800 canvas scaled into the window.
#[derive(Clone, Copy)]
struct View {
    s: f32,
    ox: f32,
    oy: f32,
}

impl View {
    fn now() -> View {
        let s = (screen_width() / W).min(screen_height() / H);
        View {
            s,
            ox: (screen_width() - W * s) / 2.0,
            oy: (screen_height() - H * s) / 2.0,
        }
    }
    fn to_logical(&self, x: f32, y: f32) -> (f32, f32) {
        ((x - self.ox) / self.s, (y - self.oy) / self.s)
    }
    fn x(&self, x: f32) -> f32 {
        self.ox + x * self.s
    }
    fn y(&self, y: f32) -> f32 {
        self.oy + y * self.s
    }
    fn l(&self, v: f32) -> f32 {
        v * self.s
    }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        draw_rectangle(self.x(x), self.y(y), self.l(w), self.l(h), c);
    }
    fn round_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
        let r = r.min(w / 2.0).min(h / 2.0);
        self.rect(x + r, y, w - 2.0 * r, h, c);
        self.rect(x, y + r, w, h - 2.0 * r, c);
        for (cx, cy) in [
            (x + r, y + r),
            (x + w - r, y + r),
            (x + r, y + h - r),
            (x + w - r, y + h - r),
        ] {
            draw_circle(self.x(cx), self.y(cy), self.l(r), c);
        }
    }
    fn outline(&self, x: f32, y: f32, w: f32, h: f32, t: f32, c: Color) {
        draw_rectangle_lines(self.x(x), self.y(y), self.l(w), self.l(h), self.l(t), c);
    }
    fn text(&self, s: &str, x: f32, y: f32, size: f32, c: Color) {
        draw_text(s, self.x(x), self.y(y), self.l(size), c);
    }
    fn text_center(&self, s: &str, cx: f32, cy: f32, size: f32, c: Color) {
        let m = measure_text(s, None, self.l(size) as u16, 1.0);
        draw_text(
            s,
            self.x(cx) - m.width / 2.0,
            self.y(cy) + m.offset_y / 2.0 - self.l(2.0),
            self.l(size),
            c,
        );
    }
    fn circle(&self, x: f32, y: f32, r: f32, c: Color) {
        draw_circle(self.x(x), self.y(y), self.l(r), c);
    }
    fn arc(&self, cx: f32, cy: f32, r: f32, from_deg: f32, to_deg: f32, thick: f32, c: Color) {
        let steps = 18;
        for i in 0..steps {
            let a0 = (from_deg + (to_deg - from_deg) * i as f32 / steps as f32).to_radians();
            let a1 = (from_deg + (to_deg - from_deg) * (i + 1) as f32 / steps as f32).to_radians();
            draw_line(
                self.x(cx + r * a0.cos()),
                self.y(cy - r * a0.sin()),
                self.x(cx + r * a1.cos()),
                self.y(cy - r * a1.sin()),
                self.l(thick),
                c,
            );
        }
    }
}

/// Break a message into lines of at most `width` characters at spaces.
fn wrap(msg: &str, width: usize) -> Vec<String> {
    let mut out = vec![];
    let mut line = String::new();
    for word in msg.split(' ') {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            out.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

fn to_color(c: Rgb) -> Color {
    Color::from_rgba(c.0, c.1, c.2, 255)
}

fn scale(c: Rgb, f: f32) -> Rgb {
    let m = |v: u8| ((v as f32) * f).round().clamp(0.0, 255.0) as u8;
    Rgb(m(c.0), m(c.1), m(c.2))
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Rgb(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

const PALETTE: [Rgb; 12] = [
    Rgb(0xFF, 0x00, 0x00),
    Rgb(0xFF, 0x60, 0x00),
    Rgb(0xFF, 0xB9, 0x0F),
    Rgb(0xFF, 0xFF, 0x00),
    Rgb(0x00, 0xFF, 0x00),
    Rgb(0x00, 0xFF, 0x80),
    Rgb(0x00, 0xFF, 0xFF),
    Rgb(0x00, 0x80, 0xFF),
    Rgb(0x00, 0x00, 0xFF),
    Rgb(0x80, 0x00, 0xFF),
    Rgb(0xFF, 0x00, 0xFF),
    Rgb(0xFF, 0xFF, 0xFF),
];

/// Counts of what was drawn last frame (the self-test checks them).
#[derive(Default, Clone, Copy)]
struct Drawn {
    leds: usize,
    style_buttons: usize,
    status_line: bool,
    device_line: bool,
}

pub struct App {
    pub settings: Settings,
    slot: usize,
    focus: usize,
    widget_count: usize,
    hot_widget: usize,
    dragging: Option<usize>,
    log: Vec<String>,
    pub device_label: String,
    pub device_ok: bool,
    pending: Option<Receiver<Result<ApplyReport, String>>>,
    diag_pending: Option<Receiver<Result<String, String>>>,
    pub sim: Option<SimController>,
    pub busy: bool,
    time: f32,
    drawn: Drawn,
    preview_mode: GamepadMode,
    persist: bool,
}

enum Action {
    None,
    Apply(bool),
    Detect,
}

impl App {
    fn new() -> App {
        let mut a = App {
            settings: load_settings().unwrap_or_default(),
            slot: 0,
            focus: usize::MAX,
            widget_count: 0,
            hot_widget: 0,
            dragging: None,
            log: vec![],
            device_label: String::new(),
            device_ok: false,
            pending: None,
            diag_pending: None,
            sim: None,
            busy: false,
            time: 0.0,
            drawn: Drawn::default(),
            preview_mode: GamepadMode::XInput,
            persist: true,
        };
        a.detect();
        a
    }

    fn say(&mut self, s: impl Into<String>) {
        self.log.push(s.into());
        if self.log.len() > 6 {
            self.log.remove(0);
        }
    }

    fn detect(&mut self) {
        let c = device::find_candidates();
        match device::pick(&c) {
            Some(p) => {
                self.device_ok = true;
                self.device_label = format!("Claw-Controller: {}", p.path);
                self.sim = None;
                self.say(format!("Gefunden: {} (PID {:04X})", p.path, p.pid));
            }
            None => {
                self.device_ok = false;
                self.device_label = "Kein Claw gefunden: Vorschau".into();
                self.sim = Some(SimController::new());
                if c.is_empty() {
                    self.say("Kein Claw-Controller gefunden: nur Vorschau.");
                } else {
                    self.say("Claw gefunden, aber ohne Befehls-Schnittstelle (Report 15).");
                }
            }
        }
    }

    fn start_apply(&mut self, save: bool) {
        if self.busy {
            return;
        }
        if self.persist {
            save_settings(&self.settings);
        }
        let s = self.settings.clone();
        if let Some(sim) = self.sim.as_mut() {
            sim.mode = self.preview_mode;
            let r = device::apply(sim, &s, save, false, &device::Target::default());
            self.finish(r);
            return;
        }
        self.busy = true;
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let r = match device::open_device() {
                Ok((mut d, target)) => device::apply(d.as_mut(), &s, save, false, &target),
                Err(e) => Err(e),
            };
            let _ = tx.send(r);
        });
        self.pending = Some(rx);
        self.say(if save { "Speichere dauerhaft ..." } else { "Sende an den Controller ..." });
    }

    fn finish(&mut self, r: Result<ApplyReport, String>) {
        self.busy = false;
        match r {
            Ok(rep) => {
                let target = if self.sim.is_some() {
                    "Nur Vorschau, nichts an einen Controller gesendet"
                } else {
                    "Controller"
                };
                let mode = rep
                    .mode
                    .map(|m| format!(", Modus {}", m.label()))
                    .unwrap_or_default();
                self.say(format!(
                    "{}: {} Pakete übertragen{}{}.",
                    target,
                    rep.packets_sent,
                    crate::cli::save_text(&rep),
                    mode
                ));
            }
            Err(e) => self.say(format!("Fehler: {e}")),
        }
    }

    fn start_diagnose(&mut self) {
        self.detect();
        if self.diag_pending.is_some() {
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::diag::write(None));
        });
        self.diag_pending = Some(rx);
        self.say("Diagnose läuft ...");
    }

    fn poll(&mut self) {
        if let Some(rx) = &self.diag_pending {
            if let Ok(r) = rx.try_recv() {
                self.diag_pending = None;
                match r {
                    Ok(p) => self.say(format!("Diagnose gespeichert: {p}")),
                    Err(e) => self.say(format!("Diagnose fehlgeschlagen: {e}")),
                }
            }
        }
        if let Some(rx) = &self.pending {
            if let Ok(r) = rx.try_recv() {
                self.pending = None;
                self.finish(r);
            }
        }
    }

    // ---- widgets -------------------------------------------------------

    fn button(
        &mut self,
        v: &View,
        inp: &Input,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        label: &str,
        selected: bool,
        enabled: bool,
    ) -> bool {
        let id = self.widget_count;
        self.widget_count += 1;
        let over = inp.mx >= x && inp.mx <= x + w && inp.my >= y && inp.my <= y + h;
        let focused = self.focus == id;
        let col = if !enabled {
            Color::new(0.14, 0.145, 0.17, 1.0)
        } else if selected {
            ACCENT
        } else if over {
            BTN_HOT
        } else {
            BTN
        };
        v.round_rect(x, y, w, h, 10.0, col);
        if focused {
            v.outline(x - 3.0, y - 3.0, w + 6.0, h + 6.0, 2.0, WHITE);
        }
        v.text_center(label, x + w / 2.0, y + h / 2.0, 24.0, if enabled { TEXT } else { DIM });
        if over {
            self.hot_widget = id;
        }
        enabled && ((over && inp.pressed) || (focused && inp.enter))
    }

    fn slider(
        &mut self,
        v: &View,
        inp: &Input,
        id: usize,
        x: f32,
        y: f32,
        w: f32,
        value: u8,
        max: u8,
        fill: Color,
        label: &str,
    ) -> Option<u8> {
        let h = 22.0;
        let over = inp.mx >= x - 6.0 && inp.mx <= x + w + 6.0 && inp.my >= y - 8.0 && inp.my <= y + h + 8.0;
        if over && inp.pressed {
            self.dragging = Some(id);
        }
        if !inp.down {
            if self.dragging == Some(id) {
                self.dragging = None;
            }
        }
        v.text(label, x - 34.0, y + 17.0, 22.0, DIM);
        v.round_rect(x, y, w, h, 11.0, BTN);
        let t = value as f32 / max as f32;
        v.round_rect(x, y, (w * t).max(h), h, 11.0, fill);
        v.circle(x + w * t, y + h / 2.0, 14.0, WHITE);
        v.text(&format!("{value}"), x + w + 14.0, y + 17.0, 22.0, TEXT);
        if self.dragging == Some(id) && (inp.down || inp.pressed) {
            let nt = ((inp.mx - x) / w).clamp(0.0, 1.0);
            let nv = (nt * max as f32).round() as u8;
            if nv != value {
                return Some(nv);
            }
        }
        None
    }

    // ---- the frame -----------------------------------------------------

    fn frame(&mut self, v: &View, inp: &Input, dt: f32) -> Action {
        self.time += dt;
        self.widget_count = 0;
        self.drawn = Drawn::default();
        let mut action = Action::None;
        clear_background(BG);

        // header
        v.rect(0.0, 0.0, W, 70.0, PANEL);
        v.rect(0.0, 68.0, W, 2.0, ACCENT);
        v.text("Claw Licht", 30.0, 46.0, 40.0, TEXT);
        v.text("RGB für MSI Claw unter SteamOS", 230.0, 44.0, 22.0, DIM);
        let dc = if self.device_ok { Color::new(0.3, 0.85, 0.45, 1.0) } else { Color::new(0.95, 0.7, 0.2, 1.0) };
        v.circle(800.0, 36.0, 8.0, dc);
        v.text(&self.device_label.clone(), 818.0, 44.0, 22.0, TEXT);
        self.drawn.device_line = true;

        // preview panel
        v.round_rect(20.0, 88.0, 590.0, 520.0, 14.0, PANEL);
        v.text("Vorschau", 40.0, 122.0, 26.0, DIM);
        self.draw_preview(v);

        // log panel
        v.round_rect(20.0, 622.0, 590.0, 160.0, 14.0, PANEL);
        v.text("Meldungen", 40.0, 652.0, 22.0, DIM);
        // newest message first, wrapped, older ones below while there is room
        let mut rows: Vec<(String, bool)> = vec![];
        for (k, msg) in self.log.iter().rev().enumerate() {
            for l in wrap(msg, 56) {
                rows.push((l, k == 0));
            }
        }
        for (i, (l, newest)) in rows.iter().take(4).enumerate() {
            v.text(l, 40.0, 684.0 + i as f32 * 26.0, 21.0, if *newest { TEXT } else { DIM });
        }
        self.drawn.status_line = true;

        // controls panel
        v.round_rect(630.0, 88.0, 630.0, 694.0, 14.0, PANEL);
        let px = 650.0;
        v.text("Effekt", px, 120.0, 24.0, DIM);
        for (i, st) in Style::ALL.iter().enumerate() {
            let bx = px + (i % 3) as f32 * 198.0;
            let by = 134.0 + (i / 3) as f32 * 60.0;
            let sel = self.settings.style == *st;
            if self.button(v, inp, bx, by, 188.0, 50.0, st.label(), sel, true) {
                self.settings.style = *st;
                self.slot = 0;
            }
            self.drawn.style_buttons += 1;
        }

        let style = self.settings.style;
        let colors_on = style.has_colors();
        v.text("Farben", px, 278.0, 24.0, DIM);
        let custom = self.settings.color_mode == ColorMode::Custom;
        if self.button(v, inp, px, 290.0, 290.0, 44.0, "MSI-Regenbogen", colors_on && !custom, colors_on) {
            self.settings.color_mode = ColorMode::Rainbow;
        }
        if self.button(v, inp, px + 300.0, 290.0, 290.0, 44.0, "Eigene Farben", colors_on && custom, colors_on) {
            self.settings.color_mode = ColorMode::Custom;
        }
        let own_on = colors_on && custom;
        let slots = style.color_slots();
        // colour slots
        for k in 0..4 {
            let bx = px + k as f32 * 76.0;
            let by = 346.0;
            let present = k < slots && own_on;
            let c = self.settings.style_colors_mut()[k];
            let id = self.widget_count;
            self.widget_count += 1;
            let over = inp.mx >= bx && inp.mx <= bx + 66.0 && inp.my >= by && inp.my <= by + 44.0;
            if present {
                v.round_rect(bx, by, 66.0, 44.0, 8.0, to_color(c));
                if self.slot == k {
                    v.outline(bx - 3.0, by - 3.0, 72.0, 50.0, 3.0, WHITE);
                }
                if self.focus == id {
                    v.outline(bx - 6.0, by - 6.0, 78.0, 56.0, 2.0, ACCENT);
                }
                if (over && inp.pressed) || (self.focus == id && inp.enter) {
                    self.slot = k;
                }
            } else {
                v.round_rect(bx, by, 66.0, 44.0, 8.0, Color::new(0.15, 0.155, 0.18, 1.0));
            }
        }
        if self.slot >= slots.max(1) {
            self.slot = 0;
        }
        let hex = if own_on {
            format!("Farbe {}: #{}", self.slot + 1, self.settings.style_colors_mut()[self.slot].hex())
        } else if colors_on {
            "Rot, Gelb, Grün, Blau".to_string()
        } else {
            "Dieser Effekt hat keine Farbwahl".to_string()
        };
        v.text(&hex, px + 316.0, 376.0, 22.0, if own_on { TEXT } else { DIM });
        // palette
        for (k, pc) in PALETTE.iter().enumerate() {
            let bx = px + k as f32 * 49.0;
            let by = 402.0;
            let over = inp.mx >= bx && inp.mx <= bx + 42.0 && inp.my >= by && inp.my <= by + 32.0;
            v.round_rect(bx, by, 42.0, 32.0, 6.0, if own_on { to_color(*pc) } else { Color::new(0.15, 0.155, 0.18, 1.0) });
            if own_on && over && inp.pressed {
                let slot = self.slot;
                self.settings.style_colors_mut()[slot] = *pc;
            }
        }
        // RGB sliders
        if own_on {
            let slot = self.slot;
            let c = self.settings.style_colors_mut()[slot];
            if let Some(nv) = self.slider(v, inp, 101, px + 34.0, 450.0, 480.0, c.0, 255, Color::new(0.85, 0.2, 0.2, 1.0), "R") {
                self.settings.style_colors_mut()[slot].0 = nv;
            }
            if let Some(nv) = self.slider(v, inp, 102, px + 34.0, 484.0, 480.0, c.1, 255, Color::new(0.2, 0.75, 0.3, 1.0), "G") {
                self.settings.style_colors_mut()[slot].1 = nv;
            }
            if let Some(nv) = self.slider(v, inp, 103, px + 34.0, 518.0, 480.0, c.2, 255, Color::new(0.25, 0.4, 0.95, 1.0), "B") {
                self.settings.style_colors_mut()[slot].2 = nv;
            }
        }

        // speed and direction
        v.text("Tempo", px, 574.0, 24.0, DIM);
        for (i, sp) in Speed::ALL.iter().enumerate() {
            let sel = style.has_speed() && self.settings.speed == *sp;
            if self.button(v, inp, px + i as f32 * 100.0, 586.0, 94.0, 44.0, sp.label(), sel, style.has_speed()) {
                self.settings.speed = *sp;
            }
        }
        let wave = style == Style::Wave;
        v.text("Richtung", px + 312.0, 574.0, 24.0, DIM);
        let d = self.settings.direction;
        if self.button(v, inp, px + 312.0, 586.0, 136.0, 44.0, "Uhrzeiger", wave && d == Direction::Clockwise, wave) {
            self.settings.direction = Direction::Clockwise;
        }
        if self.button(v, inp, px + 454.0, 586.0, 136.0, 44.0, "Gegen", wave && d == Direction::CounterClockwise, wave) {
            self.settings.direction = Direction::CounterClockwise;
        }

        // brightness
        v.text("Helligkeit", px, 662.0, 24.0, DIM);
        let b = self.settings.brightness;
        if let Some(nv) = self.slider(v, inp, 104, px + 150.0, 645.0, 350.0, b, 100, Color::new(0.9, 0.9, 0.9, 1.0), "") {
            self.settings.brightness = nv;
        }

        // actions
        let busy = self.busy;
        if self.button(v, inp, px, 700.0, 190.0, 64.0, "Anwenden", false, !busy) {
            action = Action::Apply(false);
        }
        if self.button(v, inp, px + 200.0, 700.0, 230.0, 64.0, "Dauerhaft speichern", false, !busy) {
            action = Action::Apply(true);
        }
        if self.button(v, inp, px + 440.0, 700.0, 150.0, 64.0, "Diagnose", false, !busy) {
            action = Action::Detect;
        }

        // keyboard focus
        if inp.next {
            self.focus = if self.focus >= self.widget_count { 0 } else { (self.focus + 1) % self.widget_count };
        }
        if inp.prev {
            self.focus = if self.focus == 0 || self.focus >= self.widget_count { self.widget_count - 1 } else { self.focus - 1 };
        }
        let _ = self.hot_widget;
        action
    }

    fn draw_preview(&mut self, v: &View) {
        let anim = build_animation(&self.settings, Some(self.preview_mode));
        let n = anim.keyframe_count.max(1) as usize;
        // estimated: time per keyframe from MSI's speed scale (0..20, higher is faster)
        let per = 0.25 + (SPEED_MAX - anim.speed.min(SPEED_MAX)) as f32 * 0.12;
        let pos = if n == 1 { 0.0 } else { (self.time / per) % n as f32 };
        let i0 = pos.floor() as usize % n;
        let i1 = (i0 + 1) % n;
        let t = pos.fract();
        let bri = anim.brightness as f32 / 100.0;
        let led = |k: usize| scale(mix(anim.frames[i0][k], anim.frames[i1][k], t), bri);
        let frame: Frame = std::array::from_fn(led);

        // controller body
        let body = Color::new(0.16, 0.165, 0.19, 1.0);
        v.round_rect(50.0, 170.0, 530.0, 330.0, 60.0, body);
        v.round_rect(175.0, 195.0, 280.0, 170.0, 12.0, Color::new(0.05, 0.05, 0.06, 1.0));
        v.text_center("Bildschirm", 315.0, 280.0, 20.0, DIM);

        // sticks: left high on the left, right low on the right (as on the Claw)
        let sticks = [(110.0, 255.0), (520.0, 410.0)];
        for (si, (cx, cy)) in sticks.iter().enumerate() {
            v.circle(*cx, *cy, 46.0, Color::new(0.09, 0.09, 0.11, 1.0));
            // quarter 0=ul 1=ur 2=dr 3=dl -> angle ranges (y up)
            let ranges = [(95.0, 175.0), (5.0, 85.0), (275.0, 355.0), (185.0, 265.0)];
            for (q, (a0, a1)) in ranges.iter().enumerate() {
                let c = quarter(&frame, si, q);
                let glow = to_color(c);
                v.arc(*cx, *cy, 44.0, *a0, *a1, 9.0, glow);
                self.drawn.leds += 1;
            }
            v.circle(*cx, *cy, 28.0, Color::new(0.22, 0.225, 0.26, 1.0));
            v.circle(*cx, *cy, 20.0, Color::new(0.28, 0.285, 0.32, 1.0));
        }
        // ABXY with its light
        let (ax, ay) = (520.0, 250.0);
        let abxy = to_color(frame[8]);
        v.circle(ax, ay, 52.0, Color::new(abxy.r, abxy.g, abxy.b, 0.35));
        for (dx, dy, l) in [(0.0, -26.0, "Y"), (26.0, 0.0, "B"), (0.0, 26.0, "A"), (-26.0, 0.0, "X")] {
            v.circle(ax + dx, ay + dy, 13.0, Color::new(0.24, 0.245, 0.28, 1.0));
            v.text_center(l, ax + dx, ay + dy, 18.0, abxy);
        }
        self.drawn.leds += 1;
        // d-pad
        let (dx, dy) = (110.0, 410.0);
        v.rect(dx - 10.0, dy - 32.0, 20.0, 64.0, Color::new(0.24, 0.245, 0.28, 1.0));
        v.rect(dx - 32.0, dy - 10.0, 64.0, 20.0, Color::new(0.24, 0.245, 0.28, 1.0));

        // caption
        let info = match self.settings.style {
            Style::Off => "Alle LEDs aus".to_string(),
            Style::InfoMode => format!("Farbe zeigt den Controller-Modus ({})", self.preview_mode.label()),
            _ => format!("{} Bild(er), Tempo-Wert {} von 20, Helligkeit {}", n, anim.speed, anim.brightness),
        };
        v.text(&info, 40.0, 540.0, 21.0, DIM);
        v.text("Je Stick 4 LEDs im Ring, dazu 1 LED unter ABXY", 40.0, 568.0, 21.0, DIM);
        v.text("Animation in der Vorschau ist angenähert", 40.0, 594.0, 18.0, Color::new(0.45, 0.47, 0.52, 1.0));
    }
}

// ---- remembered settings ------------------------------------------------

fn settings_path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))?;
    Some(base.join("claw-licht").join("einstellungen.txt"))
}

fn save_settings(s: &Settings) {
    let Some(p) = settings_path() else { return };
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    let mut out = format!(
        "style={}\nmode={}\nspeed={}\nccw={}\nbrightness={}\n",
        s.style.cli_name(),
        if s.color_mode == ColorMode::Custom { "custom" } else { "rainbow" },
        match s.speed {
            Speed::Slow => "slow",
            Speed::Medium => "medium",
            Speed::Fast => "fast",
        },
        s.direction == Direction::CounterClockwise,
        s.brightness
    );
    for (i, st) in Style::ALL.iter().enumerate() {
        let cols: Vec<String> = s.colors[i].iter().map(|c| c.hex()).collect();
        out += &format!("colors.{}={}\n", st.cli_name(), cols.join(","));
    }
    let _ = std::fs::write(p, out);
}

fn load_settings() -> Option<Settings> {
    let text = std::fs::read_to_string(settings_path()?).ok()?;
    let mut s = Settings::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        match k {
            "style" => s.style = Style::from_cli(v).unwrap_or(s.style),
            "mode" => s.color_mode = if v == "custom" { ColorMode::Custom } else { ColorMode::Rainbow },
            "speed" => s.speed = Speed::from_cli(v).unwrap_or(s.speed),
            "ccw" => s.direction = if v == "true" { Direction::CounterClockwise } else { Direction::Clockwise },
            "brightness" => s.brightness = v.parse().unwrap_or(100).min(100),
            _ => {
                if let Some(name) = k.strip_prefix("colors.") {
                    if let Some(i) = Style::ALL.iter().position(|x| x.cli_name() == name) {
                        for (j, c) in v.split(',').take(4).enumerate() {
                            if let Some(rgb) = Rgb::parse(c) {
                                s.colors[i][j] = rgb;
                            }
                        }
                    }
                }
            }
        }
    }
    Some(s)
}

// ---- run loop, screenshot and self-test --------------------------------

fn save_screen(path: &str) {
    let img = get_screen_data();
    if let Some(dir) = std::path::Path::new(path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    img.export_png(path);
}

pub async fn run(mode: RunMode) {
    let mut app = App::new();
    match mode {
        RunMode::Normal => loop {
            let v = View::now();
            let inp = Input::read(&v);
            app.poll();
            match app.frame(&v, &inp, get_frame_time()) {
                Action::Apply(save) => app.start_apply(save),
                Action::Detect => app.start_diagnose(),
                Action::None => {}
            }
            next_frame().await;
        },
        RunMode::Screenshot(path) => {
            for _ in 0..120 {
                let v = View::now();
                let inp = Input { mx: -1.0, my: -1.0, ..Default::default() };
                app.frame(&v, &inp, 1.0 / 60.0);
                next_frame().await;
            }
            let v = View::now();
            app.frame(&v, &Input { mx: -1.0, my: -1.0, ..Default::default() }, 1.0 / 60.0);
            save_screen(&path);
            std::process::exit(0);
        }
        RunMode::SelfTest(path) => {
            let json = self_test(&mut app).await;
            if let Some(dir) = std::path::Path::new(&path).parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&path, json);
            std::process::exit(0);
        }
    }
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Click at a point of the logical canvas for one frame, then release.
async fn click(app: &mut App, x: f32, y: f32) -> Action {
    let v = View::now();
    let a = app.frame(&v, &Input { mx: x, my: y, pressed: true, down: true, ..Default::default() }, 1.0 / 60.0);
    next_frame().await;
    let v = View::now();
    app.frame(&v, &Input { mx: x, my: y, ..Default::default() }, 1.0 / 60.0);
    next_frame().await;
    a
}

async fn idle(app: &mut App, frames: usize) {
    for _ in 0..frames {
        let v = View::now();
        app.frame(&v, &Input { mx: -1.0, my: -1.0, ..Default::default() }, 1.0 / 60.0);
        next_frame().await;
    }
}

async fn self_test(app: &mut App) -> String {
    // always use the pretend controller so the test never touches real hardware
    app.persist = false;
    app.settings = Settings::default();
    app.sim = Some(SimController::new());
    app.device_ok = false;
    app.device_label = "Selbsttest (simulierter Controller)".into();
    idle(app, 10).await;

    let mut steps: Vec<(String, bool, String)> = vec![];

    // move: pick "Welle", own colours, a palette colour, drag a slider
    let before = app.settings.clone();
    click(app, 650.0 + 1.0 * 198.0 + 94.0, 134.0 + 60.0 + 25.0).await; // Welle (2nd row, middle)
    let wave = app.settings.style == Style::Wave;
    click(app, 650.0 + 300.0 + 145.0, 312.0).await; // Eigene Farben
    let custom = app.settings.color_mode == ColorMode::Custom;
    click(app, 650.0 + 1.0 * 76.0 + 33.0, 368.0).await; // slot 2
    click(app, 650.0 + 8.0 * 49.0 + 21.0, 418.0).await; // palette blue
    let slot_blue = app.settings.style_colors()[1] == Rgb(0, 0, 0xFF);
    click(app, 650.0 + 454.0 + 68.0, 608.0).await; // Gegen
    let ccw = app.settings.direction == Direction::CounterClockwise;
    let moved = wave && custom && slot_blue && ccw && app.settings != before;
    steps.push((
        "move".into(),
        moved,
        format!(
            "Effekt gewählt: {} (Welle={wave}), eigene Farben={custom}, Farbe 2 = #{} ({slot_blue}), Richtung gegen den Uhrzeiger={ccw}",
            app.settings.style.label(),
            app.settings.style_colors()[1].hex()
        ),
    ));

    // act: press "Anwenden" and "Dauerhaft speichern" against the simulated controller
    let a = click(app, 650.0 + 95.0, 732.0).await;
    if let Action::Apply(save) = a {
        app.start_apply(save);
    }
    let expect = serialize_light_write(&build_animation(&app.settings, None));
    let (written_ok, first_hdr, sent) = {
        let sim = app.sim.as_ref().unwrap();
        let writes: Vec<&Vec<u8>> = sim.sent.iter().filter(|p| p[4] == CMD_WRITE_PROFILE).collect();
        let hdr = writes.first().map(|p| hex_bytes(&p[..9])).unwrap_or_default();
        (sim.light_bytes() == &expect[..], hdr, sim.sent.len())
    };
    let a2 = click(app, 650.0 + 200.0 + 115.0, 732.0).await;
    if let Action::Apply(save) = a2 {
        app.start_apply(save);
    }
    let rom = app.sim.as_ref().unwrap().rom_saves;
    let hdr_ok = first_hdr == "0F 00 00 3C 21 01 02 4A 37";
    // the Welle frames as MSI builds them: frame 2 of counter-clockwise starts with colour 2
    let f1_ok = expect[5 + 27 + 3 * 3..5 + 27 + 3 * 3 + 3] == [0, 0, 0xFF];
    let real = if app.device_ok { "echtes Gerät" } else { "kein echtes Gerät angeschlossen: nur gegen den simulierten Controller geprüft" };
    steps.push((
        "act".into(),
        written_ok && hdr_ok && rom == 1 && f1_ok,
        format!(
            "{sent} Pakete gesendet, erstes Schreibpaket {first_hdr}; Lichtbereich im Controller stimmt = {written_ok}; dauerhaft gespeichert {rom}x; {real}"
        ),
    ));

    idle(app, 30).await;
    let d = app.drawn;
    let hud_ok = d.leds == 9 && d.style_buttons == 6 && d.status_line && d.device_line;
    steps.push((
        "hud".into(),
        hud_ok,
        format!(
            "{} LEDs in der Vorschau, {} Effekt-Knöpfe, Gerätezeile und Meldungen gezeichnet",
            d.leds, d.style_buttons
        ),
    ));

    let body: Vec<String> = steps
        .iter()
        .map(|(s, p, d)| format!("    {{\"step\": \"{}\", \"passed\": {}, \"detail\": \"{}\"}}", s, p, esc(d)))
        .collect();
    format!("{{\n  \"version\": 1,\n  \"steps\": [\n{}\n  ]\n}}\n", body.join(",\n"))
}
