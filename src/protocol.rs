//! The Claw's light protocol, as MSI Center M uses it (see MECHANICS.md for where
//! every constant comes from). Pure functions only: no I/O here.

/// USB vendor id of the Claw's gamepad controller.
pub const VID: u16 = 0x0DB0;
/// Product ids MSI Center M accepts for the controller.
pub const PIDS: [u16; 2] = [0x1901, 0x1902];
/// Output report id of the vendor-specific interface that takes commands.
pub const REPORT_ID: u8 = 0x0F;
/// Every command starts with these four bytes, then the command byte.
pub const HEADER: [u8; 4] = [0x0F, 0x00, 0x00, 0x3C];
pub const PACKET_LEN: usize = 64;
/// Most profile bytes one packet carries.
pub const MAX_CHUNK: usize = 55;

pub const CMD_READ_PROFILE: u8 = 0x04;
pub const ACK_READ_PROFILE: u8 = 0x05;
pub const CMD_WRITE_PROFILE: u8 = 0x21;
pub const CMD_SYNC_TO_ROM: u8 = 0x22;
pub const CMD_READ_MODE: u8 = 0x26;
pub const ACK_MODE: u8 = 0x27;
/// Replies whose command byte is one of these are never an acknowledgement.
pub const NOT_ACK: [u8; 4] = [0xF4, 0x0A, 0x27, 0x30];

/// Profile number used when writing; reads use profile 0 (as MSI does).
pub const WRITE_PROFILE_NUM: u8 = 1;
pub const READ_PROFILE_NUM: u8 = 0;

/// Where the light block starts inside the controller profile (MSI Center M's layout;
/// the Linux hid-msi driver calls it rgb_addr_new = 0x024A).
pub const LIGHT_OFFSET: u16 = 586;
/// Older controller firmware keeps it here (hid-msi rgb_addr_old = 0x01FA).
pub const LIGHT_OFFSET_OLD: u16 = 0x01FA;

/// Light address for a controller firmware version (USB bcdDevice), using the same rule as
/// the Linux hid-msi driver (claw_features_supported): 1.66+, 2.17+ and 3.x+ use the new
/// address; older firmware the old one. Unknown version: MSI Center M's address.
pub fn light_offset_for_firmware(bcd: Option<u16>) -> u16 {
    let Some(b) = bcd else { return LIGHT_OFFSET };
    let (major, minor) = (b >> 8, b & 0xFF);
    match major {
        0x01 if minor >= 0x66 => LIGHT_OFFSET,
        0x02 if minor >= 0x17 => LIGHT_OFFSET,
        m if m >= 0x03 => LIGHT_OFFSET,
        _ => LIGHT_OFFSET_OLD,
    }
}
/// The whole light block: index + 4 animations + 2 bytes.
pub const LIGHT_BLOCK_LEN: usize = 883;
/// One animation: 4 bytes + 8 keyframes of 9 LEDs x RGB.
pub const ANIMATION_LEN: usize = 220;
/// What we write: active-animation index + animation 0.
pub const WRITE_LEN: usize = 1 + ANIMATION_LEN;
pub const EFFECT_NUM: u8 = 9;
pub const SPEED_MAX: u8 = 20;
pub const KEYFRAMES: usize = 8;
pub const LEDS: usize = 9;
/// Time to wait for a reply before sending again, and how often.
pub const ACK_TIMEOUT_MS: u64 = 1000;
pub const MAX_RESENDS: u32 = 5;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const BLACK: Rgb = Rgb(0, 0, 0);
    pub fn hex(&self) -> String {
        format!("{:02X}{:02X}{:02X}", self.0, self.1, self.2)
    }
    pub fn parse(s: &str) -> Option<Rgb> {
        let s = s.trim().trim_start_matches('#');
        if s.len() == 3 {
            let v: Vec<u8> = s
                .chars()
                .map(|c| c.to_digit(16).map(|d| (d * 17) as u8))
                .collect::<Option<Vec<_>>>()?;
            return Some(Rgb(v[0], v[1], v[2]));
        }
        if s.len() != 6 {
            return None;
        }
        let n = u32::from_str_radix(s, 16).ok()?;
        Some(Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
    }
}

pub const RED: Rgb = Rgb(0xFF, 0, 0);
pub const YELLOW: Rgb = Rgb(0xFF, 0xFF, 0);
pub const GREEN: Rgb = Rgb(0, 0xFF, 0);
pub const CYAN: Rgb = Rgb(0, 0xFF, 0xFF);
pub const BLUE: Rgb = Rgb(0, 0, 0xFF);
pub const MAGENTA: Rgb = Rgb(0xFF, 0, 0xFF);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Off,
    Steady,
    Breath,
    ColorCycle,
    Wave,
    InfoMode,
}

impl Style {
    pub const ALL: [Style; 6] = [
        Style::Off,
        Style::Steady,
        Style::Breath,
        Style::ColorCycle,
        Style::Wave,
        Style::InfoMode,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Style::Off => "Aus",
            Style::Steady => "Statisch",
            Style::Breath => "Atmen",
            Style::ColorCycle => "Farbwechsel",
            Style::Wave => "Welle",
            Style::InfoMode => "Info-Modus",
        }
    }
    pub fn cli_name(self) -> &'static str {
        match self {
            Style::Off => "off",
            Style::Steady => "steady",
            Style::Breath => "breath",
            Style::ColorCycle => "cycle",
            Style::Wave => "wave",
            Style::InfoMode => "info",
        }
    }
    pub fn from_cli(s: &str) -> Option<Style> {
        Style::ALL.iter().copied().find(|x| {
            x.cli_name() == s.to_lowercase() || x.label().to_lowercase() == s.to_lowercase()
        })
    }
    /// How many own colours the style takes in "Eigene Farben".
    pub fn color_slots(self) -> usize {
        match self {
            Style::Steady => 1,
            Style::Breath => 2,
            Style::ColorCycle => 3,
            Style::Wave => 4,
            _ => 0,
        }
    }
    pub fn has_speed(self) -> bool {
        matches!(self, Style::Breath | Style::ColorCycle | Style::Wave)
    }
    pub fn has_colors(self) -> bool {
        self.color_slots() > 0
    }
}

/// MSI calls these Type1 (its own rainbow preset) and Type2 (your colours).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColorMode {
    Rainbow,
    Custom,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Speed {
    Slow,
    Medium,
    Fast,
}

impl Speed {
    pub const ALL: [Speed; 3] = [Speed::Slow, Speed::Medium, Speed::Fast];
    pub fn label(self) -> &'static str {
        match self {
            Speed::Slow => "Langsam",
            Speed::Medium => "Mittel",
            Speed::Fast => "Schnell",
        }
    }
    pub fn from_cli(s: &str) -> Option<Speed> {
        match s.to_lowercase().as_str() {
            "slow" | "langsam" => Some(Speed::Slow),
            "medium" | "mittel" => Some(Speed::Medium),
            "fast" | "schnell" => Some(Speed::Fast),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    Clockwise,
    CounterClockwise,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GamepadMode {
    Offline,
    XInput,
    DInput,
    Msi,
    Desktop,
    Bios,
    Testing,
    Unknown(u8),
}

impl GamepadMode {
    pub fn from_byte(b: u8) -> GamepadMode {
        match b {
            0 => GamepadMode::Offline,
            1 => GamepadMode::XInput,
            2 => GamepadMode::DInput,
            3 => GamepadMode::Msi,
            4 => GamepadMode::Desktop,
            5 => GamepadMode::Bios,
            6 => GamepadMode::Testing,
            x => GamepadMode::Unknown(x),
        }
    }
    pub fn label(self) -> String {
        match self {
            GamepadMode::Offline => "Offline".into(),
            GamepadMode::XInput => "Gamepad (XInput)".into(),
            GamepadMode::DInput => "DInput".into(),
            GamepadMode::Msi => "MSI-Modus".into(),
            GamepadMode::Desktop => "Desktop".into(),
            GamepadMode::Bios => "BIOS".into(),
            GamepadMode::Testing => "Test".into(),
            GamepadMode::Unknown(x) => format!("unbekannt ({x})"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub style: Style,
    pub color_mode: ColorMode,
    /// Own colours per style (index = Style as usize), up to 4 each.
    pub colors: [[Rgb; 4]; 6],
    pub speed: Speed,
    pub direction: Direction,
    /// 0..=100. MSI Center M only sends 0 (off) or 100 (on).
    pub brightness: u8,
}

/// MSI Center M's default own colours per style.
pub fn default_colors(style: Style) -> [Rgb; 4] {
    let b = Rgb::BLACK;
    match style {
        Style::Steady => [CYAN, b, b, b],
        Style::Breath => [Rgb(0x00, 0xFF, 0x80), Rgb(0xFF, 0xB9, 0x0F), b, b],
        Style::ColorCycle => [RED, Rgb(0xFF, 0x3C, 0x3C), Rgb(0xFF, 0x96, 0x96), b],
        Style::Wave => [
            RED,
            Rgb(0xFF, 0x3C, 0x3C),
            Rgb(0xFF, 0x96, 0x96),
            Rgb(0xFF, 0xFF, 0xFF),
        ],
        _ => [b; 4],
    }
}

impl Default for Settings {
    fn default() -> Self {
        let mut colors = [[Rgb::BLACK; 4]; 6];
        for (i, s) in Style::ALL.iter().enumerate() {
            colors[i] = default_colors(*s);
        }
        Settings {
            style: Style::Steady,
            color_mode: ColorMode::Rainbow,
            colors,
            speed: Speed::Medium,
            direction: Direction::Clockwise,
            brightness: 100,
        }
    }
}

impl Settings {
    pub fn style_colors(&self) -> &[Rgb] {
        let i = Style::ALL.iter().position(|s| *s == self.style).unwrap();
        &self.colors[i][..self.style.color_slots()]
    }
    pub fn style_colors_mut(&mut self) -> &mut [Rgb; 4] {
        let i = Style::ALL.iter().position(|s| *s == self.style).unwrap();
        &mut self.colors[i]
    }
}

pub type Frame = [Rgb; LEDS];

/// LED order inside one keyframe (as the controller reads it).
pub const LED_NAMES: [&str; LEDS] = [
    "Linker Stick unten links",
    "Linker Stick unten rechts",
    "Linker Stick oben rechts",
    "Linker Stick oben links",
    "Rechter Stick oben rechts",
    "Rechter Stick oben links",
    "Rechter Stick unten links",
    "Rechter Stick unten rechts",
    "ABXY",
];

/// One frame from four quarter colours (up-left, up-right, down-right, down-left),
/// both sticks the same; ABXY takes the first.
pub fn stick_frame(ul: Rgb, ur: Rgb, dr: Rgb, dl: Rgb) -> Frame {
    [dl, dr, ur, ul, ur, ul, dl, dr, ul]
}

pub fn solid_frame(c: Rgb) -> Frame {
    [c; LEDS]
}

/// Quarter colour of a frame for the preview: (stick 0=left 1=right, quarter 0=ul 1=ur 2=dr 3=dl).
pub fn quarter(frame: &Frame, stick: usize, q: usize) -> Rgb {
    let left = [3usize, 2, 1, 0];
    let right = [5usize, 4, 7, 6];
    if stick == 0 {
        frame[left[q]]
    } else {
        frame[right[q]]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    pub keyframe_count: u8,
    /// MSI's speed scale, 0..=20, higher is faster.
    pub speed: u8,
    pub brightness: u8,
    pub frames: [Frame; KEYFRAMES],
}

/// Rotate four colours: clockwise frame k moves every colour k places on.
fn rotated(c: &[Rgb; 4], k: usize, clockwise: bool) -> [Rgb; 4] {
    let mut out = [Rgb::BLACK; 4];
    for i in 0..4 {
        let src = if clockwise { (i + 4 - k % 4) % 4 } else { (i + k) % 4 };
        out[i] = c[src];
    }
    out
}

fn speed_for(style: Style, speed: Speed) -> u8 {
    match (style, speed) {
        (Style::Breath, Speed::Slow) => 11,
        (Style::Breath, Speed::Medium) => 14,
        (Style::Breath, Speed::Fast) => 17,
        (Style::ColorCycle, Speed::Slow) => 13,
        (Style::ColorCycle, Speed::Medium) => 15,
        (Style::ColorCycle, Speed::Fast) => 17,
        (Style::Wave, Speed::Slow) => 14,
        (Style::Wave, Speed::Medium) => 17,
        (Style::Wave, Speed::Fast) => 20,
        (Style::Off, _) => 15,
        _ => 17,
    }
}

/// What the controller should play for these settings.
/// `mode` is the gamepad mode the controller reported (only Info-Modus uses it).
pub fn build_animation(s: &Settings, mode: Option<GamepadMode>) -> Animation {
    let mut a = Animation {
        keyframe_count: 1,
        speed: speed_for(s.style, s.speed),
        brightness: s.brightness.min(100),
        frames: [[Rgb::BLACK; LEDS]; KEYFRAMES],
    };
    let rainbow = [RED, YELLOW, GREEN, BLUE];
    let own = s.style_colors();
    let own4 = {
        let mut o = [Rgb::BLACK; 4];
        for (i, c) in own.iter().enumerate() {
            o[i] = *c;
        }
        o
    };
    let custom = s.color_mode == ColorMode::Custom;
    match s.style {
        Style::Off => {}
        Style::Steady => {
            a.frames[0] = if custom {
                solid_frame(own4[0])
            } else {
                stick_frame(rainbow[0], rainbow[1], rainbow[2], rainbow[3])
            };
        }
        Style::Breath => {
            if custom {
                a.keyframe_count = 4;
                a.frames[0] = solid_frame(own4[0]);
                a.frames[2] = solid_frame(own4[1]);
            } else {
                a.keyframe_count = 2;
                a.frames[0] = stick_frame(rainbow[0], rainbow[1], rainbow[2], rainbow[3]);
            }
        }
        Style::ColorCycle => {
            if custom {
                a.keyframe_count = 3;
                for i in 0..3 {
                    a.frames[i] = solid_frame(own4[i]);
                }
            } else {
                a.keyframe_count = 6;
                for (i, c) in [RED, YELLOW, GREEN, CYAN, BLUE, MAGENTA].iter().enumerate() {
                    a.frames[i] = solid_frame(*c);
                }
            }
        }
        Style::Wave => {
            a.keyframe_count = 4;
            let base = if custom { own4 } else { rainbow };
            let cw = s.direction == Direction::Clockwise;
            for k in 0..4 {
                let r = rotated(&base, k, cw);
                a.frames[k] = stick_frame(r[0], r[1], r[2], r[3]);
            }
        }
        Style::InfoMode => {
            a.frames[0] = match mode {
                Some(GamepadMode::Desktop) => solid_frame(BLUE),
                Some(GamepadMode::XInput) => solid_frame(GREEN),
                Some(GamepadMode::Msi) => solid_frame(RED),
                _ => solid_frame(Rgb::BLACK),
            };
        }
    }
    a
}

/// The speed byte as MSI writes it: |max(speed, 0) - 20|, kept within 0..=20
/// (AnimationInfo.speedInvert, RVA 0x6168, isParse = false).
pub fn speed_invert(speed: i32) -> u8 {
    let s = speed.max(0);
    (s - SPEED_MAX as i32).abs().clamp(0, SPEED_MAX as i32) as u8
}

/// The 221 bytes written at LIGHT_OFFSET: active animation 0, then animation 0
/// (LightProfile.Serialize RVA 0x6E20 + AnimationInfo.Serialize RVA 0x60B8).
pub fn serialize_light_write(a: &Animation) -> Vec<u8> {
    let mut v = Vec::with_capacity(WRITE_LEN);
    v.push(0); // active animation index
    v.push(if a.keyframe_count == 0 { 1 } else { a.keyframe_count }); // "<= 0 -> 1"
    v.push(EFFECT_NUM);
    v.push(speed_invert(a.speed as i32)); // the controller counts speed backwards
    v.push(a.brightness);
    for f in &a.frames {
        for c in f {
            v.push(c.0);
            v.push(c.1);
            v.push(c.2);
        }
    }
    debug_assert_eq!(v.len(), WRITE_LEN);
    v
}

pub fn command(cmd: u8, extra: &[u8]) -> [u8; PACKET_LEN] {
    let mut p = [0u8; PACKET_LEN];
    p[..4].copy_from_slice(&HEADER);
    p[4] = cmd;
    p[5..5 + extra.len()].copy_from_slice(extra);
    p
}

/// Profile write packets, 55 bytes each.
pub fn write_packets(data: &[u8], offset: u16) -> Vec<[u8; PACKET_LEN]> {
    data.chunks(MAX_CHUNK)
        .enumerate()
        .map(|(i, chunk)| {
            let off = offset as usize + i * MAX_CHUNK;
            let mut p = command(
                CMD_WRITE_PROFILE,
                &[WRITE_PROFILE_NUM, (off / 256) as u8, (off % 256) as u8, chunk.len() as u8],
            );
            p[9..9 + chunk.len()].copy_from_slice(chunk);
            p
        })
        .collect()
}

/// Profile read requests covering `len` bytes from `offset`.
pub fn read_packets(offset: u16, len: usize) -> Vec<[u8; PACKET_LEN]> {
    let mut out = vec![];
    let mut done = 0;
    while done < len {
        let n = (len - done).min(MAX_CHUNK);
        let off = offset as usize + done;
        out.push(command(
            CMD_READ_PROFILE,
            &[READ_PROFILE_NUM, (off / 256) as u8, (off % 256) as u8, n as u8],
        ));
        done += n;
    }
    out
}

pub fn sync_to_rom_packet() -> [u8; PACKET_LEN] {
    command(CMD_SYNC_TO_ROM, &[])
}

pub fn read_mode_packet() -> [u8; PACKET_LEN] {
    command(CMD_READ_MODE, &[])
}

/// Does `reply` acknowledge `request`?
pub fn is_ack_for(request: &[u8], reply: &[u8]) -> bool {
    if reply.len() <= 8 {
        return false;
    }
    if request[4] == CMD_READ_PROFILE {
        return reply[4] == ACK_READ_PROFILE
            && reply[6] == request[6]
            && reply[7] == request[7]
            && reply[8] == request[8];
    }
    if request[4] == CMD_READ_MODE {
        return reply[4] == ACK_MODE;
    }
    !NOT_ACK.contains(&reply[4])
}

/// What the light block read back from the controller says, and whether it looks right.
#[derive(Debug, Clone)]
pub struct BlockCheck {
    pub ok: bool,
    pub active_index: u8,
    pub effects: [u8; 4],
    pub keyframes: [u8; 4],
    pub message: String,
}

pub fn check_light_block(b: &[u8]) -> BlockCheck {
    let mut effects = [0u8; 4];
    let mut keyframes = [0u8; 4];
    for i in 0..4 {
        let base = 1 + i * ANIMATION_LEN;
        if b.len() > base + 1 {
            keyframes[i] = b[base];
            effects[i] = b[base + 1];
        }
    }
    let active = b.first().copied().unwrap_or(255);
    let ok = b.len() >= WRITE_LEN
        && active < 4
        && effects[0] == EFFECT_NUM
        && (1..=KEYFRAMES as u8).contains(&keyframes[0]);
    let message = if ok {
        format!(
            "Lichtbereich erkannt (aktive Animation {active}, Effekt-Kennungen {:?})",
            effects
        )
    } else {
        format!(
            "Lichtbereich sieht anders aus als erwartet (aktive Animation {active}, Effekt-Kennungen {:?}, Bilder {:?}). Zur Sicherheit wird nichts geschrieben.",
            effects, keyframes
        )
    };
    BlockCheck {
        ok,
        active_index: active,
        effects,
        keyframes,
        message,
    }
}

pub fn hex_bytes(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_write_header() {
        let s = Settings::default();
        let data = serialize_light_write(&build_animation(&s, None));
        assert_eq!(data.len(), 221);
        let p = write_packets(&data, LIGHT_OFFSET);
        assert_eq!(p.len(), 5);
        assert_eq!(&p[0][..9], &[0x0F, 0, 0, 0x3C, 0x21, 1, 0x02, 0x4A, 0x37]);
        assert_eq!(&p[4][5..9], &[1, 0x03, 0x26, 1]);
    }

    #[test]
    fn firmware_address() {
        assert_eq!(light_offset_for_firmware(Some(0x0314)), 586); // Claw A8, firmware 0314
        assert_eq!(light_offset_for_firmware(Some(0x0166)), 586);
        assert_eq!(light_offset_for_firmware(Some(0x0163)), 0x01FA);
        assert_eq!(light_offset_for_firmware(Some(0x0216)), 0x01FA);
        assert_eq!(light_offset_for_firmware(None), 586);
    }

    #[test]
    fn speed_invert_matches_msi() {
        // AnimationInfo.speedInvert(speed, false): |speed - 20| clamped to 0..=20, negatives -> 0 first
        assert_eq!(speed_invert(17), 3);
        assert_eq!(speed_invert(20), 0);
        assert_eq!(speed_invert(11), 9);
        assert_eq!(speed_invert(0), 20);
        assert_eq!(speed_invert(-5), 20);
        assert_eq!(speed_invert(25), 5);
        assert_eq!(speed_invert(60), 20);
    }

    #[test]
    fn steady_red() {
        let mut s = Settings::default();
        s.color_mode = ColorMode::Custom;
        s.style_colors_mut()[0] = RED;
        let d = serialize_light_write(&build_animation(&s, None));
        assert_eq!(&d[..5], &[0, 1, 9, 3, 100]);
        assert_eq!(&d[5..8], &[255, 0, 0]);
    }
}
