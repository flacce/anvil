//! Deterministic, zero-timer visual effects for the Anvil login view.
//!
//! Computes static deterministic assets and lightweight metrics in Rust while
//! delegating all continuous motion to GPU-composited CSS animations/transforms.

use std::collections::VecDeque;
use std::sync::OnceLock;

use wasm_bindgen::{Clamped, JsCast};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, ImageData};

pub const FIELD_W: u32 = 48;
pub const FIELD_H: u32 = 27;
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

    pub fn field_class(self) -> &'static str {
        match self {
            Self::Idle => "auth-field-layer",
            Self::Verifying => "auth-field-layer is-verifying",
            Self::Rejected { .. } => "auth-field-layer is-rejected",
            Self::Ok => "auth-field-layer is-ok",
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

/// Sliding-window keystroke interval meter driving CSS transform variables only.
#[derive(Clone, Debug)]
pub struct CadenceMeter {
    last_ts_ms: Option<f64>,
    intervals: VecDeque<f64>,
}

impl Default for CadenceMeter {
    fn default() -> Self {
        Self {
            last_ts_ms: None,
            intervals: VecDeque::with_capacity(16),
        }
    }
}

impl CadenceMeter {
    /// Returns normalized visual amplitude in [0.35, 1.45] for CSS `scaleY`.
    pub fn record_keydown(&mut self, now_ms: f64) -> f64 {
        if let Some(prev) = self.last_ts_ms {
            let dt = (now_ms - prev).clamp(18.0, 1200.0);
            if self.intervals.len() >= 16 {
                self.intervals.pop_front();
            }
            self.intervals.push_back(dt);
        }
        self.last_ts_ms = Some(now_ms);
        self.amplitude()
    }

    fn amplitude(&self) -> f64 {
        if self.intervals.is_empty() {
            return 0.72;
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
        let tempo = (1.0 - (mean - 90.0) / 520.0).clamp(0.15, 1.0);
        let jitter = (std_dev / 260.0).clamp(0.0, 0.55);
        (0.42 + tempo * 0.68 + jitter * 0.35).clamp(0.35, 1.45)
    }
}

/// Cached seamless repeating SVG waveform path across viewBox="0 0 640 34".
/// Computed once in Rust and shared across login, live executor, and log views.
pub fn cached_wave_path() -> &'static str {
    static WAVE: OnceLock<String> = OnceLock::new();
    WAVE.get_or_init(seamless_wave_path).as_str()
}

/// Generates a seamless repeating SVG waveform path across viewBox="0 0 640 34".
/// Exactly 2 full periods so CSS `translateX(-50%)` loops invisibly at 60/120Hz.
pub fn seamless_wave_path() -> String {
    let total_w = 640.0_f64;
    let period = 320.0_f64;
    let mid_y = 17.0_f64;
    let steps = 96_usize;
    let tau = std::f64::consts::TAU;

    let mut path = String::with_capacity(1200);
    for i in 0..=steps {
        let x = (i as f64 / steps as f64) * total_w;
        let theta = (x / period) * tau;
        let y = mid_y + (theta * 2.0).sin() * 7.4 + (theta * 3.0 + 0.8).sin() * 3.2;
        if i == 0 {
            path.push_str(&format!("M{x:.1} {y:.1}"));
        } else {
            path.push_str(&format!(" L{x:.1} {y:.1}"));
        }
    }
    path
}

/// Renders a single deterministic 48x27 atmosphere texture onto the canvas.
/// Called only on mount and state transitions — never in a timer loop.
pub fn render_ambient_field(canvas: &HtmlCanvasElement, state: AuthState) {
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

    let is_err = matches!(state, AuthState::Rejected { .. });
    let is_ok = matches!(state, AuthState::Ok);
    let seed = if is_err {
        3.1
    } else if is_ok {
        1.7
    } else {
        0.0
    };

    for y in 0..h {
        let ny = y as f64 / h as f64;
        for x in 0..w {
            let nx = x as f64 / w as f64;
            let n1 = fbm(nx * 2.8 + seed, ny * 2.2 - seed * 0.4);
            let n2 = fbm(nx * 1.9 + n1 * 0.9 + 4.3, ny * 1.8 - n1 * 0.7);
            let dx = nx - 0.52;
            let dy = ny - 0.48;
            let radial = (1.0 - (dx * dx + dy * dy) * 1.75).clamp(0.0, 1.0);

            let (mut r, mut g, mut b) = if is_err {
                (
                    38.0 + n1 * 126.0 + radial * 54.0,
                    10.0 + n2 * 24.0 + radial * 14.0,
                    28.0 + n1 * 48.0 + n2 * 36.0,
                )
            } else if is_ok {
                (
                    8.0 + n1 * 14.0,
                    36.0 + n1 * 96.0 + radial * 48.0,
                    28.0 + n2 * 76.0 + radial * 30.0,
                )
            } else {
                (
                    8.0 + n1 * 20.0 + radial * 22.0,
                    14.0 + n1 * 62.0 + n2 * 56.0 + radial * 30.0,
                    26.0 + n1 * 94.0 + n2 * 74.0 + radial * 38.0,
                )
            };

            // Slight vignette edge darkening keeps the card focal point crisp.
            let vig = 0.72 + radial * 0.28;
            r *= vig;
            g *= vig;
            b *= vig;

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

/// Returns a cached deterministic ~1.6KB grayscale PNG grain texture as a CSS `url(...)`.
pub fn grain_data_url() -> &'static str {
    static URL: OnceLock<String> = OnceLock::new();
    URL.get_or_init(|| {
        let png = build_grain_png(GRAIN_SIZE);
        format!("url(data:image/png;base64,{})", base64_encode(&png))
    })
}

fn build_grain_png(size: u32) -> Vec<u8> {
    const BAYER4: [[u8; 4]; 4] = [
        [0, 8, 2, 10],
        [12, 4, 14, 6],
        [3, 11, 1, 9],
        [15, 7, 13, 5],
    ];

    let stride = 1 + (size as usize) * 2;
    let mut raw = Vec::with_capacity(stride * size as usize);
    for y in 0..size {
        raw.push(0);
        for x in 0..size {
            let b = BAYER4[(y & 3) as usize][(x & 3) as usize] as f64 / 15.0;
            let h = hash2(x as i32 + 19, y as i32 + 73);
            let lum = (110.0 + (b * 0.45 + h * 0.55) * 120.0).clamp(0.0, 255.0) as u8;
            let alpha = (6.0 + h * 11.0).clamp(0.0, 255.0) as u8;
            raw.push(lum);
            raw.push(alpha);
        }
    }

    let zdata = zlib_stored(&raw);

    let mut png = Vec::with_capacity(zdata.len() + 64);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&size.to_be_bytes());
    ihdr[4..8].copy_from_slice(&size.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = 4;
    ihdr[10] = 0;
    ihdr[11] = 0;
    ihdr[12] = 0;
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
    out.push(0x78);
    out.push(0x01);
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
