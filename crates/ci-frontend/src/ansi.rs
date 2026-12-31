//! Pure-Rust ANSI SGR escape-code parser, error classifier, and safe HTML escaper.

pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn classify_line(plain: &str) -> &'static str {
    let upper = plain.to_ascii_uppercase();
    if upper.contains("ERROR")
        || upper.contains("FAILED")
        || upper.contains("FAILURE")
        || upper.contains("FATAL")
        || upper.contains("EXCEPTION")
        || upper.contains("TRACEBACK")
        || upper.contains("BUILD FAILURE")
        || plain.contains("致命错误")
        || plain.contains("错误：")
        || plain.contains("错误:")
        || plain.contains("失败")
        || plain.contains("异常")
        || plain.contains("没有那个设备或地址")
        || plain.contains("权限被拒绝")
        || plain.contains("未找到")
    {
        "is-error"
    } else if upper.contains("WARN")
        || upper.contains("DEPRECATED")
        || plain.contains("警告")
    {
        "is-warn"
    } else {
        ""
    }
}

fn ansi_fg(code: u32) -> Option<&'static str> {
    match code {
        30 => Some("#64748b"),
        31 => Some("#fb7185"),
        32 => Some("#4ade80"),
        33 => Some("#fbbf24"),
        34 => Some("#60a5fa"),
        35 => Some("#c084fc"),
        36 => Some("#22d3ee"),
        37 => Some("#e2e8f0"),
        90 => Some("#94a3b8"),
        91 => Some("#fda4af"),
        92 => Some("#86efac"),
        93 => Some("#fde047"),
        94 => Some("#93c5fd"),
        95 => Some("#d8b4fe"),
        96 => Some("#67e8f9"),
        97 => Some("#f8fafc"),
        _ => None,
    }
}

/// Converts a raw ANSI-colored log line into safe HTML with optional case-insensitive highlight.
pub fn ansi_to_html(raw: &str, highlight: &str) -> String {
    let mut fg: Option<&'static str> = None;
    let mut bold = false;
    let mut dim = false;
    let mut underline = false;
    let mut out = String::with_capacity(raw.len() + 32);
    let mut buf = String::new();

    let flush = |out: &mut String,
                 buf: &mut String,
                 fg: Option<&'static str>,
                 bold: bool,
                 dim: bool,
                 underline: bool| {
        if buf.is_empty() {
            return;
        }
        let escaped = highlight_escaped(&escape_html(buf), highlight);
        buf.clear();
        let mut styles = Vec::new();
        if let Some(c) = fg {
            styles.push(format!("color:{c}"));
        }
        if bold {
            styles.push("font-weight:700".to_string());
        }
        if dim {
            styles.push("opacity:0.65".to_string());
        }
        if underline {
            styles.push("text-decoration:underline".to_string());
        }
        if styles.is_empty() {
            out.push_str(&escaped);
        } else {
            out.push_str(&format!("<span style=\"{}\">{escaped}</span>", styles.join(";")));
        }
    };

    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            flush(&mut out, &mut buf, fg, bold, dim, underline);
            i += 2;
            let start = i;
            while i < bytes.len() && !bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            let seq = &raw[start..i];
            if i < bytes.len() && bytes[i] == b'm' {
                for part in seq.split(';') {
                    let code = part.parse::<u32>().unwrap_or(0);
                    match code {
                        0 => {
                            fg = None;
                            bold = false;
                            dim = false;
                            underline = false;
                        }
                        1 => bold = true,
                        2 => dim = true,
                        4 => underline = true,
                        22 => {
                            bold = false;
                            dim = false;
                        }
                        24 => underline = false,
                        39 => fg = None,
                        c => {
                            if let Some(color) = ansi_fg(c) {
                                fg = Some(color);
                            }
                        }
                    }
                }
            }
            if i < bytes.len() {
                i += 1;
            }
        } else {
            let ch = raw[i..].chars().next().unwrap();
            buf.push(ch);
            i += ch.len_utf8();
        }
    }
    flush(&mut out, &mut buf, fg, bold, dim, underline);
    out
}

fn highlight_escaped(escaped: &str, query: &str) -> String {
    let q = query.trim();
    if q.is_empty() {
        return escaped.to_string();
    }
    let q_esc = escape_html(q);
    let q_low = q_esc.to_ascii_lowercase();
    let src_low = escaped.to_ascii_lowercase();
    let mut out = String::with_capacity(escaped.len() + 16);
    let mut pos = 0;
    while let Some(rel) = src_low[pos..].find(&q_low) {
        let abs = pos + rel;
        let end = abs + q_low.len();
        if escaped.is_char_boundary(abs) && escaped.is_char_boundary(end) {
            out.push_str(&escaped[pos..abs]);
            out.push_str("<mark class=\"hl\">");
            out.push_str(&escaped[abs..end]);
            out.push_str("</mark>");
            pos = end;
        } else {
            break;
        }
    }
    out.push_str(&escaped[pos..]);
    out
}
