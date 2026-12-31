//! Deterministic, low-overhead visual effects for the Anvil login view.
//!
//! Keeps deterministic math in Rust and delegates per-frame compositing to the
//! browser pipeline (CSS blur, CSS variables, transforms, and SVG paths).

use std::collections::VecDeque;
use std::sync::OnceLock;

use wasm_bindgen::{Clamped, JsCast};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, ImageData};

pub const FIELD_W: u32 = 64;
pub const FIELD_H: u32 = 36;
const GRAIN_SIZE: u32 = 24;

/// Single state machine driving button copy, card motion, waveform tint, and field energy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthState {
    Idle,
    Verifying,
    Rejected { code: u16 },
    Ok,
}

impl AuthState {
    pub fn button_label(self) -> &'static str {
        match self {
            Self::Idle => "进入控制台",
            Self::Verifying => "验证凭据中...",
            Self::Rejected { code: 401 | 403 } => "重试登录",
            Self::Rejected {
                code: 0 | 408 | 502 | 503 | 504,
            } => "网络异常，重试",
            Self::Rejected { .. } => "重试登录",
            Self::Ok => "验证通过",
        }
    }

    pub fn card_class(self) -> &'static str {
        match self {
            Self::Idle => "auth-card",
            Self::Verifying => "auth-card is-verifying",
            Self::Rejected { code: 401 | 403 } => "auth-card is-rejected shake-cred",
            Self::Rejected {
                code: 0 | 408 | 502 | 503 | 504,
            } => "auth-card is-rejected shake-net",
            Self::Rejected { .. } => "auth-card is-rejected shake-soft",
            Self::Ok => "auth-card is-ok",
        }
    }

    pub fn wave_class(self) -> &'static str {
        match self {
            Self::Idle => "auth-wave idle",
            Self::Verifying => "auth-wave verifying",
            Self::Rejected { .. } => "auth-wave rejected",
            Self::Ok => "auth-wave ok",
        }
    }

    pub fn is_busy(self) -> bool {
        matches!(self, Self::Verifying | Self::Ok)
    }

    pub fn error_hint(self) -> Option<&'static str> {
        match self {
            Self::Rejected { code: 401 | 403 } => Some("凭证校验未通过"),
            Self::Rejected {
                code: 0 | 408 | 502 | 503 | 504,
            } => Some("连接超时或服务暂不可达"),
            _ => None,
        }
    }
}

/// Damped pointer parallax state written directly to CSS variables (no VDOM updates).
#[derive(Clone, Copy, Debug)]
pub struct ParallaxState {
    pub cur_x: f64,
    pub cur_y: f64,
}

impl Default for ParallaxState {
    fn default() -> Self {
        Self {
            cur_x: 0.0,
            cur_y: 0.0,
        }
    }
}

impl ParallaxState {
    /// Clamps target coordinates to [-1, 1] and applies simple exponential damping.
    pub fn step(&mut self, target_x: f64, target_y: f64, alpha: f64) -> (f64, f64) {
        let tx = target_x.clamp(-1.0, 1.0);
        let ty = target_y.clamp(-1.0, 1.0);
        let a = alpha.clamp(0.0, 1.0);
        self.cur_x += (tx - self.cur_x) * a;
        self.cur_y += (ty - self.cur_y) * a;
        (self.cur_x, self.cur_y)
    }
}

/// Sliding-window keystroke interval meter used purely as a visual metaphor.
#[derive(Clone, Debug)]
pub struct CadenceMeter {
    last_ts_ms: Option<f64>,
    intervals: VecDeque<f64>,
    phase: f64,
    energy: f64,
}

impl Default for CadenceMeter {
    fn default() -> Self {
        Self {
            last_ts_ms: None,
            intervals: VecDeque::with_capacity(16),
            phase: 0.0,
            energy: 0.14,
        }
    }
}

impl CadenceMeter {
    pub fn record_keydown(&mut self, now_ms: f64) {
        if let Some(prev) = self.last_ts_ms {
            let dt = (now_ms - prev).clamp(18.0, 1200.0);
            if self.intervals.len() >= 16 {
                self.intervals.pop_front();
            }
            self.intervals.push_back(dt);
        }
        self.last_ts_ms = Some(now_ms);
        self.phase += 0.58;
        self.energy = self.compute_energy();
    }

    pub fn decay(&mut self, state: AuthState) {
        self.phase += match state {
            AuthState::Verifying => 0.42,
            AuthState::Rejected { .. } => 0.30,
            AuthState::Ok => 0.22,
            AuthState::Idle => 0.16,
        };
        let target = match state {
            AuthState::Verifying => 0.62,
            AuthState::Rejected { .. } => 0.85,
            AuthState::Ok => 0.35,
            AuthState::Idle => 0.14,
        };
        self.energy += (target - self.energy) * 0.12;
    }

    fn compute_energy(&self) -> f64 {
        if self.intervals.is_empty() {
            return 0.26;
        }
        let n = self.intervals.len() as f64;
        let mean = self.intervals.iter().sum::<f64>() / n;
        let var = self
            .intervals
            .iter()
            .map(|x| {
                let d = *x - mean;
                d * d
            })
            .sum::<f64>()
            / n;
        let std_dev = var.sqrt();
        // Fast typing and rhythmic variance both raise visual amplitude gently.
        let tempo = (1.0 - (mean - 90.0) / 520.0).clamp(0.12, 1.0);
        let jitter = (std_dev / 260.0).clamp(0.0, 0.55);
        (0.20 + tempo * 0.52 + jitter * 0.35).clamp(0.16, 1.0)
    }

    /// Generates a smooth SVG path inside viewBox="0 0 320 34".
    pub fn svg_path(&self, state: AuthState) -> String {
        let width = 320.0_f64;
        let mid_y = 17.0_f64;
        let steps = 40_usize;
        let amp = match state {
            AuthState::Idle => 2.2 + self.energy * 9.5,
            AuthState::Verifying => 7.5 + self.energy * 4.5,
            AuthState::Rejected { .. } => 11.5,
            AuthState::Ok => 4.2,
        };
        let freq = match state {
            AuthState::Verifying => 0.28,
            AuthState::Rejected { .. } => 0.38,
            AuthState::Ok => 0.14,
            AuthState::Idle => 0.18 + self.energy * 0.11,
        };

        let mut path = String::with_capacity(512);
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            let x = t * width;
            // Taper ends cleanly into the card hairline.
            let env = (t * std::f64::consts::PI).sin().powf(1.35);
            let s1 = (t * 28.0 * freq + self.phase).sin();
            let s2 = (t * 53.0 * freq - self.phase * 1.35).cos() * 0.36;
            let y = mid_y + (s1 + s2) * amp * env;
            if i == 0 {
                path.push_str(&format!("M{x:.1} {y:.1}"));
            } else {
                path.push_str(&format!(" L{x:.1} {y:.1}"));
            }
        }
        path
    }
}

/// Renders a deterministic 64x36 value-noise atmosphere field onto a tiny canvas.
/// CSS blur/saturate scales it to the viewport on the compositor thread.
pub fn render_ambient_field(
    canvas: &HtmlCanvasElement,
    t: f64,
    focus_boost: f64,
    disturb: f64,
    state: AuthState,
    px: f64,
    py: f64,
) {
    let Some(ctx) = canvas
        .get_context("2d")
        .ok()
        .flatten()
        .and_then(|o| o.dyn_into::<CanvasRenderingContext2d>().ok())
    else {
        return;
    };

    let w = FIELD_W as usize;
    let h = FIELD_H as usize;
    let mut buf = vec![0u8; w * h * 4];

    let err_mix = if matches!(state, AuthState::Rejected { .. }) {
        (0.55 + disturb * 0.45).clamp(0.0, 1.0)
    } else {
        disturb.clamp(0.0, 1.0) * 0.55
    };
    let ok_mix = if matches!(state, AuthState::Ok) {
        1.0
    } else {
        0.0
    };
    let energy = 1.0 + focus_boost.clamp(0.0, 1.0) * 0.35;

    for y in 0..h {
        let ny = y as f64 / h as f64;
        for x in 0..w {
            let nx = x as f64 / w as f64;

            // Gentle domain warping with pointer offset.
            let wx = nx * 2.8 + px * 0.28 + t * 0.14;
            let wy = ny * 2.1 + py * 0.22 - t * 0.09;
            let n1 = fbm(wx, wy);
            let n2 = fbm(wx * 1.45 - t * 0.18 + n1 * 0.85, wy * 1.35 + t * 0.11);

            // Soft vignette + spotlight tied to focus and cursor.
            let dx = nx - (0.52 + px * 0.12);
            let dy = ny - (0.48 + py * 0.10);
            let radial = (1.0 - (dx * dx + dy * dy) * 1.9).clamp(0.0, 1.0);

            // Base palette: deep slate -> cyan (#38bdf8) & teal (#2dd4bf)
            let mut r = 7.0 + n1 * 18.0 + radial * (20.0 * energy);
            let mut g = 12.0 + n1 * 56.0 + n2 * 52.0 * energy + radial * 26.0;
            let mut b = 22.0 + n1 * 88.0 + n2 * 70.0 * energy + radial * 34.0;

            // Subtle rose perturbation when rejected.
            if err_mix > 0.001 {
                let ripple = ((nx * 9.0 - t * 3.8).sin() * 0.5 + 0.5) * radial;
                r += err_mix * (95.0 + ripple * 55.0);
                g *= 1.0 - err_mix * 0.38;
                b *= 1.0 - err_mix * 0.22;
            }

            // Emerald bloom on success.
            if ok_mix > 0.001 {
                r *= 0.65;
                g += ok_mix * (64.0 + radial * 38.0);
                b += ok_mix * (24.0 + n2 * 18.0);
            }

            let idx = (y * w + x) * 4;
            buf[idx] = r.clamp(0.0, 255.0) as u8;
            buf[idx + 1] = g.clamp(0.0, 255.0) as u8;
            buf[idx + 2] = b.clamp(0.0, 255.0) as u8;
            buf[idx + 3] = 255;
        }
    }

    if let Ok(img) = ImageData::new_with_u8_clamped_array_and_sh(Clamped(&buf), FIELD_W, FIELD_H) {
        let _ = ctx.put_image_data(&img, 0.0, 0.0);
    }
}

fn hash2(ix: i32, iy: i32) -> f64 {
    let mut n = (ix as u32).wrapping_mul(374_761_393) ^ (iy as u32).wrapping_mul(668_265_263);
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    n ^= n >> 16;
    (n as f64) / (u32::MAX as f64)
}

fn value_noise(x: f64, y: f64) -> f64 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - x.floor();
    let fy = y - y.floor();
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);

    let a = hash2(ix, iy);
    let b = hash2(ix + 1, iy);
    let c = hash2(ix, iy + 1);
    let d = hash2(ix + 1, iy + 1);

    let top = a + (b - a) * ux;
    let bot = c + (d - c) * ux;
    top + (bot - top) * uy
}

fn fbm(x: f64, y: f64) -> f64 {
    value_noise(x, y) * 0.65 + value_noise(x * 2.03 + 11.7, y * 2.07 - 5.3) * 0.35
}

/// Returns a cached deterministic ~5KB grayscale PNG grain texture as a CSS `url(...)` value.
/// Generated once at startup to eliminate dark-mode gradient banding over backdrop-filter layers.
pub fn grain_data_url() -> &'static str {
    static URL: OnceLock<String> = OnceLock::new();
    URL.get_or_init(|| {
        let png = build_grain_png(GRAIN_SIZE);
        format!("url(data:image/png;base64,{})", base64_encode(&png))
    })
}

fn build_grain_png(size: u32) -> Vec<u8> {
    // 4x4 Bayer matrix normalized to [0..15] for subtle ordered dithering.
    const BAYER4: [[u8; 4]; 4] = [
        [0, 8, 2, 10],
        [12, 4, 14, 6],
        [3, 11, 1, 9],
        [15, 7, 13, 5],
    ];

    // Raw RGBA scanlines with filter byte 0 per row.
    let stride = 1 + (size as usize) * 2; // Grayscale + Alpha (color type 4)
    let mut raw = Vec::with_capacity(stride * size as usize);
    for y in 0..size {
        raw.push(0); // filter: None
        for x in 0..size {
            let b = BAYER4[(y & 3) as usize][(x & 3) as usize] as f64 / 15.0;
            let h = hash2(x as i32 + 19, y as i32 + 73);
            let lum = (92.0 + (b * 0.45 + h * 0.55) * 140.0).clamp(0.0, 255.0) as u8;
            let alpha = (9.0 + h * 15.0).clamp(0.0, 255.0) as u8;
            raw.push(lum);
            raw.push(alpha);
        }
    }

    let zdata = zlib_stored(&raw);

    let mut png = Vec::with_capacity(zdata.len() + 64);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]); // PNG signature

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&size.to_be_bytes());
    ihdr[4..8].copy_from_slice(&size.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 4; // color type: grayscale + alpha
    ihdr[10] = 0; // compression
    ihdr[11] = 0; // filter
    ihdr[12] = 0; // interlace
    write_chunk(&mut png, b"IHDR", &ihdr);
    write_chunk(&mut png, b"IDAT", &zdata);
    write_chunk(&mut png, b"IEND", &[]);
    png
}

fn write_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = 0xFFFF_FFFFu32;
    for &b in kind.iter().chain(data.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    out.extend_from_slice(&(!crc).to_be_bytes());
}

fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    out.push(0x78); // CMF: deflate, 32K window
    out.push(0x01); // FLG: no preset dict, fastest
    let mut remaining = data;
    while !remaining.is_empty() {
        let take = remaining.len().min(65_535);
        let is_last = take == remaining.len();
        out.push(if is_last { 0x01 } else { 0x00 });
        let len = take as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(&remaining[..take]);
        remaining = &remaining[take..];
    }
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in data {
        s1 = (s1 + b as u32) % 65_521;
        s2 = (s2 + s1) % 65_521;
    }
    let adler = (s2 << 16) | s1;
    out.extend_from_slice(&adler.to_be_bytes());
    out
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i];
        let b1 = if i + 1 < input.len() { input[i + 1] } else { 0 };
        let b2 = if i + 2 < input.len() { input[i + 2] } else { 0 };
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        out.push(if i + 1 < input.len() {
            TABLE[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if i + 2 < input.len() {
            TABLE[(b2 & 0x3F) as usize] as char
        } else {
            '='
        });
        i += 3;
    }
    out
}
