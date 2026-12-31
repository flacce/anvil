//! Typed dual-theme palette and runtime CSS injector for Anvil.
//!
//! Dark theme uses deep aurora tones (ice blue, mint teal, soft lavender).
//! Light theme uses a translucent "White Aurora" palette (creamy pearl mist,
//! ice cyan, and a delicate sakura pink glow) instead of flat pure white.

use std::fmt::Write as _;

use wasm_bindgen::JsCast;

/// Strongly-typed theme tokens shared by CSS custom properties and canvas fx.
#[derive(Clone, Copy, Debug)]
pub struct ThemePalette {
    pub color_scheme: &'static str,
    pub bg: &'static str,
    pub bg_soft: &'static str,
    pub surface: &'static str,
    pub surface_2: &'static str,
    pub surface_hover: &'static str,
    pub glass_sidebar: &'static str,
    pub glass_topbar: &'static str,
    pub glass_card: &'static str,
    pub glass_auth: &'static str,
    pub glass_drawer: &'static str,
    pub border: &'static str,
    pub border_strong: &'static str,
    pub divider: &'static str,
    pub rim_light: &'static str,
    pub text: &'static str,
    pub text_soft: &'static str,
    pub muted: &'static str,
    pub accent: &'static str,
    pub accent_2: &'static str,
    pub accent_3: &'static str,
    pub accent_text: &'static str,
    pub accent_bg: &'static str,
    pub accent_border: &'static str,
    pub ok: &'static str,
    pub ok_bg: &'static str,
    pub ok_text: &'static str,
    pub warn: &'static str,
    pub warn_bg: &'static str,
    pub warn_text: &'static str,
    pub err: &'static str,
    pub err_bg: &'static str,
    pub err_text: &'static str,
    pub shadow: &'static str,
    pub card_shadow: &'static str,
    pub card_shadow_hover: &'static str,
    pub aurora_1: &'static str,
    pub aurora_2: &'static str,
    pub aurora_3: &'static str,
    pub glow_bg: &'static str,
    pub btn_bg: &'static str,
    pub btn_hover: &'static str,
    pub btn_primary_bg: &'static str,
    pub btn_primary_fg: &'static str,
    pub input_bg: &'static str,
    pub input_subtle_bg: &'static str,
    pub chip_bg: &'static str,
    pub panel_sub_bg: &'static str,
    pub table_head_bg: &'static str,
    pub table_head_fg: &'static str,
    pub row_hover: &'static str,
    pub op_group_bg: &'static str,
    pub track_bg: &'static str,
    pub modal_backdrop: &'static str,
    pub log_head_bg: &'static str,
    pub log_toolbar_bg: &'static str,
    pub terminal_bg: &'static str,
    pub toast_bg: &'static str,
    pub wave_wrap_bg: &'static str,
    pub field_opacity_console: &'static str,
    pub field_opacity_auth: &'static str,
    pub glow_opacity_console: &'static str,
    pub grain_opacity_console: &'static str,
    pub grain_opacity_auth: &'static str,
    pub kind_maven_fg: &'static str,
    pub kind_maven_bg: &'static str,
    pub kind_maven_bd: &'static str,
    pub kind_fe_fg: &'static str,
    pub kind_fe_bg: &'static str,
    pub kind_fe_bd: &'static str,
    pub kind_sh_fg: &'static str,
    pub kind_sh_bg: &'static str,
    pub kind_sh_bd: &'static str,
    pub branch_fg: &'static str,
    pub branch_bg: &'static str,
    pub branch_bd: &'static str,
    pub mini_av_fg: &'static str,
    pub mini_av_bg: &'static str,
    pub mini_av_bd: &'static str,
    pub mark_hl_bg: &'static str,
    pub mark_hl_fg: &'static str,
}

/// Dark Aurora: deep space canvas illuminated by ice blue, mint teal, and soft lavender.
pub const DARK_AURORA: ThemePalette = ThemePalette {
    color_scheme: "dark",
    bg: "#070b14",
    bg_soft: "#0b1120",
    surface: "rgba(14,22,38,0.78)",
    surface_2: "rgba(21,31,51,0.88)",
    surface_hover: "rgba(26,38,64,0.92)",
    glass_sidebar: "rgba(9,15,28,0.78)",
    glass_topbar: "rgba(7,11,20,0.74)",
    glass_card: "rgba(14,22,38,0.76)",
    glass_auth: "rgba(13,20,35,0.74)",
    glass_drawer: "rgba(11,17,31,0.96)",
    border: "rgba(148,163,184,0.14)",
    border_strong: "rgba(148,163,184,0.24)",
    divider: "rgba(148,163,184,0.1)",
    rim_light: "rgba(255,255,255,0.06)",
    text: "#e6edf7",
    text_soft: "#b6c2d6",
    muted: "#7f90ab",
    accent: "#38bdf8",
    accent_2: "#2dd4bf",
    accent_3: "#a78bfa",
    accent_text: "#7dd3fc",
    accent_bg: "rgba(56,189,248,0.13)",
    accent_border: "rgba(56,189,248,0.34)",
    ok: "#10b981",
    ok_bg: "rgba(16,185,129,0.12)",
    ok_text: "#6ee7b7",
    warn: "#f59e0b",
    warn_bg: "rgba(245,158,11,0.13)",
    warn_text: "#fcd34d",
    err: "#f43f5e",
    err_bg: "rgba(244,63,94,0.13)",
    err_text: "#fda4af",
    shadow: "0 20px 50px rgba(0,0,0,0.45)",
    card_shadow: "0 6px 20px rgba(0,0,0,0.2),inset 0 1px 0 rgba(255,255,255,0.05)",
    card_shadow_hover: "0 14px 32px rgba(0,0,0,0.28),0 0 0 1px rgba(56,189,248,0.16)",
    aurora_1: "rgba(56,189,248,0.16)",
    aurora_2: "rgba(45,212,191,0.12)",
    aurora_3: "rgba(167,139,250,0.14)",
    glow_bg: "radial-gradient(circle,rgba(56,189,248,0.2),rgba(167,139,250,0.11) 42%,rgba(45,212,191,0.06) 64%,transparent 78%)",
    btn_bg: "rgba(30,41,59,0.72)",
    btn_hover: "rgba(51,65,85,0.88)",
    btn_primary_bg: "linear-gradient(135deg,#38bdf8,#2dd4bf 58%,#a78bfa)",
    btn_primary_fg: "#031018",
    input_bg: "rgba(7,11,20,0.82)",
    input_subtle_bg: "rgba(255,255,255,0.03)",
    chip_bg: "rgba(148,163,184,0.09)",
    panel_sub_bg: "rgba(16,24,40,0.58)",
    table_head_bg: "rgba(11,17,32,0.72)",
    table_head_fg: "#94a3b8",
    row_hover: "rgba(56,189,248,0.06)",
    op_group_bg: "rgba(15,23,42,0.38)",
    track_bg: "rgba(148,163,184,0.14)",
    modal_backdrop: "rgba(2,6,16,0.68)",
    log_head_bg: "#0b1120",
    log_toolbar_bg: "#090e1a",
    terminal_bg: "#040812",
    toast_bg: "rgba(19,28,49,0.94)",
    wave_wrap_bg: "rgba(7,11,20,0.55)",
    field_opacity_console: "0.38",
    field_opacity_auth: "0.82",
    glow_opacity_console: "0.82",
    grain_opacity_console: "0.022",
    grain_opacity_auth: "0.48",
    kind_maven_fg: "#93c5fd",
    kind_maven_bg: "rgba(59,130,246,0.12)",
    kind_maven_bd: "rgba(96,165,250,0.28)",
    kind_fe_fg: "#67e8f9",
    kind_fe_bg: "rgba(6,182,212,0.12)",
    kind_fe_bd: "rgba(34,211,238,0.28)",
    kind_sh_fg: "#c4b5fd",
    kind_sh_bg: "rgba(139,92,246,0.13)",
    kind_sh_bd: "rgba(167,139,250,0.3)",
    branch_fg: "#bae6fd",
    branch_bg: "rgba(14,116,144,0.16)",
    branch_bd: "rgba(56,189,248,0.24)",
    mini_av_fg: "#7dd3fc",
    mini_av_bg: "rgba(56,189,248,0.16)",
    mini_av_bd: "rgba(56,189,248,0.28)",
    mark_hl_bg: "rgba(245,158,11,0.35)",
    mark_hl_fg: "#fef08a",
};

/// White Aurora: creamy pearl mist washed with ice cyan and a soft sakura pink glow.
pub const WHITE_AURORA: ThemePalette = ThemePalette {
    color_scheme: "light",
    bg: "#f5f1f2",
    bg_soft: "#edf3f6",
    surface: "rgba(255,252,251,0.68)",
    surface_2: "rgba(255,253,253,0.82)",
    surface_hover: "rgba(248,252,255,0.88)",
    glass_sidebar: "rgba(250,248,250,0.66)",
    glass_topbar: "rgba(251,249,251,0.62)",
    glass_card: "rgba(255,252,251,0.64)",
    glass_auth: "rgba(255,252,252,0.68)",
    glass_drawer: "rgba(252,250,252,0.92)",
    border: "rgba(30,58,82,0.11)",
    border_strong: "rgba(30,58,82,0.2)",
    divider: "rgba(30,58,82,0.085)",
    rim_light: "rgba(255,255,255,0.86)",
    text: "#152336",
    text_soft: "#364b63",
    muted: "#62768e",
    accent: "#0891b2",
    accent_2: "#14b8a6",
    accent_3: "#e879a8",
    accent_text: "#0e7490",
    accent_bg: "rgba(8,145,178,0.11)",
    accent_border: "rgba(8,145,178,0.34)",
    ok: "#059669",
    ok_bg: "rgba(16,185,129,0.12)",
    ok_text: "#047857",
    warn: "#d97706",
    warn_bg: "rgba(245,158,11,0.14)",
    warn_text: "#b45309",
    err: "#e11d48",
    err_bg: "rgba(244,63,94,0.11)",
    err_text: "#be123c",
    shadow: "0 18px 44px rgba(40,68,94,0.12)",
    card_shadow: "0 2px 10px rgba(40,68,94,0.05),0 10px 26px rgba(103,182,212,0.08),inset 0 1px 0 rgba(255,255,255,0.86)",
    card_shadow_hover: "0 8px 24px rgba(8,145,178,0.11),0 14px 32px rgba(232,121,168,0.09),inset 0 1px 0 rgba(255,255,255,0.94)",
    aurora_1: "rgba(120,218,238,0.34)",
    aurora_2: "rgba(248,186,214,0.28)",
    aurora_3: "rgba(255,246,236,0.68)",
    glow_bg: "radial-gradient(circle,rgba(120,218,238,0.38),rgba(248,186,214,0.26) 46%,rgba(255,248,242,0.14) 70%,transparent 82%)",
    btn_bg: "rgba(255,252,251,0.72)",
    btn_hover: "rgba(255,255,255,0.92)",
    btn_primary_bg: "linear-gradient(135deg,#0891b2,#22b8cf 56%,#e879a8)",
    btn_primary_fg: "#ffffff",
    input_bg: "rgba(255,253,253,0.76)",
    input_subtle_bg: "rgba(21,35,54,0.032)",
    chip_bg: "rgba(21,35,54,0.05)",
    panel_sub_bg: "rgba(252,249,250,0.6)",
    table_head_bg: "rgba(242,246,249,0.72)",
    table_head_fg: "#4d627a",
    row_hover: "rgba(8,145,178,0.065)",
    op_group_bg: "rgba(255,252,252,0.68)",
    track_bg: "rgba(21,35,54,0.1)",
    modal_backdrop: "rgba(28,45,66,0.24)",
    log_head_bg: "rgba(248,246,248,0.92)",
    log_toolbar_bg: "rgba(244,247,250,0.9)",
    terminal_bg: "#0b1120",
    toast_bg: "rgba(255,252,252,0.9)",
    wave_wrap_bg: "rgba(245,248,251,0.66)",
    field_opacity_console: "0.78",
    field_opacity_auth: "0.96",
    glow_opacity_console: "0.68",
    grain_opacity_console: "0.015",
    grain_opacity_auth: "0.26",
    kind_maven_fg: "#1d4ed8",
    kind_maven_bg: "rgba(59,130,246,0.11)",
    kind_maven_bd: "rgba(59,130,246,0.28)",
    kind_fe_fg: "#0e7490",
    kind_fe_bg: "rgba(6,182,212,0.12)",
    kind_fe_bd: "rgba(6,182,212,0.3)",
    kind_sh_fg: "#6d28d9",
    kind_sh_bg: "rgba(139,92,246,0.11)",
    kind_sh_bd: "rgba(139,92,246,0.28)",
    branch_fg: "#0369a1",
    branch_bg: "rgba(14,165,233,0.11)",
    branch_bd: "rgba(8,145,178,0.24)",
    mini_av_fg: "#0e7490",
    mini_av_bg: "rgba(8,145,178,0.12)",
    mini_av_bd: "rgba(8,145,178,0.24)",
    mark_hl_bg: "rgba(245,158,11,0.28)",
    mark_hl_fg: "#78350f",
};

fn write_vars(out: &mut String, selector: &str, p: &ThemePalette) {
    let _ = write!(
        out,
        "{selector}{{color-scheme:{cs};--bg:{bg};--bg-soft:{bs};--surface:{sf};--surface-2:{sf2};--surface-hover:{sfh};--glass-sidebar:{gs};--glass-topbar:{gt};--glass-card:{gc};--glass-auth:{ga};--glass-drawer:{gd};--border:{bd};--border-strong:{bds};--divider:{dv};--rim-light:{rl};--text:{tx};--text-soft:{ts};--muted:{mu};--accent:{ac};--accent-2:{ac2};--accent-3:{ac3};--accent-text:{act};--accent-bg:{acb};--accent-border:{acbd};--ok:{ok};--ok-bg:{okb};--ok-text:{okt};--warn:{wa};--warn-bg:{wab};--warn-text:{wat};--err:{er};--err-bg:{erb};--err-text:{ert};--shadow:{sh};--card-shadow:{csh};--card-shadow-hover:{cshh};--aurora-1:{a1};--aurora-2:{a2};--aurora-3:{a3};--glow-bg:{gb};--btn-bg:{bb};--btn-hover:{bh};--btn-primary-bg:{bpb};--btn-primary-fg:{bpf};--input-bg:{ib};--input-subtle-bg:{isb};--chip-bg:{cb};--panel-sub-bg:{psb};--table-head-bg:{thb};--table-head-fg:{thf};--row-hover:{rh};--op-group-bg:{ogb};--track-bg:{tb};--modal-backdrop:{mb};--log-head-bg:{lhb};--log-toolbar-bg:{ltb};--terminal-bg:{tbg};--toast-bg:{tob};--wave-wrap-bg:{wwb};--field-op-console:{foc};--field-op-auth:{foa};--glow-op-console:{goc};--grain-op-console:{grc};--grain-op-auth:{gra};--kind-maven-fg:{kmf};--kind-maven-bg:{kmb};--kind-maven-bd:{kmbd};--kind-fe-fg:{kff};--kind-fe-bg:{kfb};--kind-fe-bd:{kfbd};--kind-sh-fg:{ksf};--kind-sh-bg:{ksb};--kind-sh-bd:{ksbd};--branch-fg:{bf};--branch-bg:{bbg};--branch-bd:{bbd};--mini-av-fg:{maf};--mini-av-bg:{mab};--mini-av-bd:{mabd};--mark-hl-bg:{mhb};--mark-hl-fg:{mhf}}}",
        cs = p.color_scheme,
        bg = p.bg,
        bs = p.bg_soft,
        sf = p.surface,
        sf2 = p.surface_2,
        sfh = p.surface_hover,
        gs = p.glass_sidebar,
        gt = p.glass_topbar,
        gc = p.glass_card,
        ga = p.glass_auth,
        gd = p.glass_drawer,
        bd = p.border,
        bds = p.border_strong,
        dv = p.divider,
        rl = p.rim_light,
        tx = p.text,
        ts = p.text_soft,
        mu = p.muted,
        ac = p.accent,
        ac2 = p.accent_2,
        ac3 = p.accent_3,
        act = p.accent_text,
        acb = p.accent_bg,
        acbd = p.accent_border,
        ok = p.ok,
        okb = p.ok_bg,
        okt = p.ok_text,
        wa = p.warn,
        wab = p.warn_bg,
        wat = p.warn_text,
        er = p.err,
        erb = p.err_bg,
        ert = p.err_text,
        sh = p.shadow,
        csh = p.card_shadow,
        cshh = p.card_shadow_hover,
        a1 = p.aurora_1,
        a2 = p.aurora_2,
        a3 = p.aurora_3,
        gb = p.glow_bg,
        bb = p.btn_bg,
        bh = p.btn_hover,
        bpb = p.btn_primary_bg,
        bpf = p.btn_primary_fg,
        ib = p.input_bg,
        isb = p.input_subtle_bg,
        cb = p.chip_bg,
        psb = p.panel_sub_bg,
        thb = p.table_head_bg,
        thf = p.table_head_fg,
        rh = p.row_hover,
        ogb = p.op_group_bg,
        tb = p.track_bg,
        mb = p.modal_backdrop,
        lhb = p.log_head_bg,
        ltb = p.log_toolbar_bg,
        tbg = p.terminal_bg,
        tob = p.toast_bg,
        wwb = p.wave_wrap_bg,
        foc = p.field_opacity_console,
        foa = p.field_opacity_auth,
        goc = p.glow_opacity_console,
        grc = p.grain_opacity_console,
        gra = p.grain_opacity_auth,
        kmf = p.kind_maven_fg,
        kmb = p.kind_maven_bg,
        kmbd = p.kind_maven_bd,
        kff = p.kind_fe_fg,
        kfb = p.kind_fe_bg,
        kfbd = p.kind_fe_bd,
        ksf = p.kind_sh_fg,
        ksb = p.kind_sh_bg,
        ksbd = p.kind_sh_bd,
        bf = p.branch_fg,
        bbg = p.branch_bg,
        bbd = p.branch_bd,
        maf = p.mini_av_fg,
        mab = p.mini_av_bg,
        mabd = p.mini_av_bd,
        mhb = p.mark_hl_bg,
        mhf = p.mark_hl_fg,
    );
}

/// Builds the full runtime theme stylesheet combining both palettes and
/// variable-driven aurora glass surface rules (no duplicated light overrides).
pub fn build_theme_css() -> String {
    let mut css = String::with_capacity(44_000);
    write_vars(&mut css, ":root", &DARK_AURORA);
    write_vars(&mut css, r#"html[data-theme="light"]"#, &WHITE_AURORA);

    css.push_str(COMPONENT_CSS);
    css.push_str(SURFACE_RULES);
    css
}

/// Injects `<style id="anvil-theme">` into `<head>` exactly once on startup.
pub fn inject_theme_css() {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    if doc.get_element_by_id("anvil-theme").is_some() {
        return;
    }
    let Ok(style_el) = doc.create_element("style") else {
        return;
    };
    let _ = style_el.set_attribute("id", "anvil-theme");
    style_el.set_text_content(Some(&build_theme_css()));

    if let Some(head) = doc
        .query_selector("head")
        .ok()
        .flatten()
        .or_else(|| doc.document_element())
    {
        let _ = head.append_child(style_el.unchecked_ref());
    }
}

/// Variable-driven surface, aurora glass, and color rules shared by both themes.
const SURFACE_RULES: &str = r#"
body{background:radial-gradient(960px 560px at 84% -8%,var(--aurora-1),transparent 58%),radial-gradient(780px 500px at -8% 96%,var(--aurora-2),transparent 58%),radial-gradient(640px 420px at 42% 28%,var(--aurora-3),transparent 66%),var(--bg);background-attachment:fixed;color:var(--text)}
.app-shell{background:transparent}
.auth-shell{background:radial-gradient(900px 540px at 82% -6%,var(--aurora-1),transparent 60%),radial-gradient(760px 480px at -8% 102%,var(--aurora-2),transparent 60%),var(--bg)}
.auth-field-layer{opacity:var(--field-op-auth);filter:none}
.console-field-layer{opacity:var(--field-op-console);filter:none}
.console-field-canvas{filter:blur(30px) saturate(1.18)}
.auth-field-canvas{filter:blur(22px) saturate(1.18)}
.auth-glow{background:var(--glow-bg)}
.console-glow{background:var(--glow-bg);opacity:var(--glow-op-console)}
.auth-grain{opacity:var(--grain-op-auth)}
.console-grain{opacity:var(--grain-op-console)}
.auth-card{background:var(--glass-auth);border-color:var(--border-strong);box-shadow:var(--shadow),inset 0 1px 0 var(--rim-light);backdrop-filter:blur(18px) saturate(1.36);-webkit-backdrop-filter:blur(18px) saturate(1.36)}
.auth-card-sheen{background:radial-gradient(340px circle at var(--gx) var(--gy),var(--aurora-1),var(--aurora-2) 42%,transparent 70%)}
.auth-wave-wrap{background:var(--wave-wrap-bg);border-color:var(--border)}
.auth-wave-baseline-line{background:var(--border-strong)}
.sidebar{background:var(--glass-sidebar);border-right:1px solid var(--border);backdrop-filter:blur(18px) saturate(1.32);-webkit-backdrop-filter:blur(18px) saturate(1.32)}
.topbar{background:var(--glass-topbar);border-bottom:1px solid var(--border);backdrop-filter:blur(16px) saturate(1.32);-webkit-backdrop-filter:blur(16px) saturate(1.32)}
.kpi-card,.job-card,.panel{background:var(--glass-card);border:1px solid var(--border);box-shadow:var(--card-shadow);backdrop-filter:blur(14px) saturate(1.26);-webkit-backdrop-filter:blur(14px) saturate(1.26)}
.kpi-card:hover,.job-card:hover{border-color:var(--accent-border);box-shadow:var(--card-shadow-hover)}
.job-card:hover{background:var(--surface-2)}
.kpi-card::before{background:var(--divider)}
.kpi-card.accent::before{background:color-mix(in srgb,var(--accent) 22%,transparent)}
.kpi-card.ok::before{background:color-mix(in srgb,var(--ok) 22%,transparent)}
.kpi-card.err::before{background:color-mix(in srgb,var(--err) 22%,transparent)}
.kpi-card::after{background:linear-gradient(90deg,transparent,var(--muted),transparent)}
.kpi-card.accent::after{background:linear-gradient(90deg,transparent,var(--accent),var(--accent-3),var(--accent-2),transparent)}
.kpi-card.ok::after{background:linear-gradient(90deg,transparent,var(--ok),var(--accent-2),transparent)}
.kpi-card.err::after{background:linear-gradient(90deg,transparent,var(--err),var(--accent-3),transparent)}
.admin-collapse,.exec-meter,.user-card,.cred-summary,.chain-bar,.import-result,.empty-state{background:var(--panel-sub-bg);border-color:var(--border)}
.chain-node{color:var(--text-soft);background:var(--surface-2);border-color:var(--border)}
.progress-track{background:var(--track-bg)}
.progress-fill{background:linear-gradient(90deg,var(--accent),var(--accent-2),var(--accent-3))}
.logo-mark{background:linear-gradient(135deg,var(--accent-bg),color-mix(in srgb,var(--accent-3) 18%,transparent));border:1px solid var(--accent-border);color:var(--accent-text)}
.avatar{background:linear-gradient(135deg,var(--accent),var(--accent-2) 60%,var(--accent-3));color:var(--btn-primary-fg)}
.nav-item:hover,.collapse-head:hover,.icon-btn:hover,.btn.ghost:hover{background:var(--chip-bg);color:var(--text)}
.nav-item.active{background:var(--accent-bg);color:var(--accent-text);border-color:var(--accent-border)}
.nav-item.active::before{background:linear-gradient(180deg,var(--accent),var(--accent-3))}
.nav-badge{background:var(--chip-bg);color:var(--text-soft)}
.search-box,.live-chip,.pill-tab,.seg-group,.quick-chip,.channel-opt,.batch-job-item,.chip-toggle,.log-search{background:var(--input-bg);border-color:var(--border);color:var(--text-soft)}
.search-box:focus-within,input:focus,select:focus,textarea:focus{border-color:var(--accent-border);box-shadow:0 0 0 3px var(--accent-bg)}
.pill-tab.active,.quick-chip.active{background:var(--accent-bg);color:var(--accent-text);border-color:var(--accent-border);box-shadow:0 0 0 1px color-mix(in srgb,var(--accent) 22%,transparent),0 4px 12px var(--accent-bg)}
.seg-btn.active{background:var(--accent-bg);color:var(--accent-text)}
.btn{background:var(--btn-bg);border-color:var(--border);color:var(--text)}
.btn:hover{background:var(--btn-hover);border-color:var(--border-strong)}
.btn.primary{background:var(--btn-primary-bg);color:var(--btn-primary-fg);border:none}
.btn.primary:hover:not(:disabled){box-shadow:0 6px 18px var(--accent-bg);filter:brightness(1.05)}
.btn.ghost{background:transparent;border-color:var(--border);color:var(--text-soft)}
.btn.danger{background:var(--err-bg);color:var(--err-text);border-color:color-mix(in srgb,var(--err) 38%,transparent)}
.btn.danger:hover{background:color-mix(in srgb,var(--err) 20%,transparent)}
.btn.warn{background:var(--warn-bg);color:var(--warn-text);border-color:color-mix(in srgb,var(--warn) 46%,transparent)}
.btn.warn:hover{background:color-mix(in srgb,var(--warn) 24%,transparent)}
input,select,textarea{background:var(--input-bg);border-color:var(--border);color:var(--text)}
input::placeholder,textarea::placeholder{color:var(--muted)}
.switch-row input[type="checkbox"],.chip-toggle input[type="checkbox"],.chk-dark{background:var(--input-bg);border-color:var(--border-strong)}
.switch-row input[type="checkbox"]:checked,.chip-toggle input[type="checkbox"]:checked,.chk-dark:checked{background:var(--btn-primary-bg);border-color:transparent}
.switch-row input[type="checkbox"]:checked::after,.chip-toggle input[type="checkbox"]:checked::after,.chk-dark:checked::after{border-color:var(--btn-primary-fg)}
.data-table th{background:var(--table-head-bg);color:var(--table-head-fg);border-bottom-color:var(--border-strong)}
.data-table td{border-bottom-color:var(--divider);color:var(--text-soft)}
.data-table tbody tr:hover{background:var(--row-hover);box-shadow:inset 3px 0 0 var(--accent)}
.data-table tbody tr:hover .job-name-title{color:var(--accent-text)}
.meta-chip{color:var(--text-soft);background:var(--chip-bg);border-color:var(--border)}
.meta-chip.view-chip{color:var(--text-soft);background:var(--chip-bg);border-color:var(--border)}
.meta-chip.kind-maven{color:var(--kind-maven-fg);background:var(--kind-maven-bg);border-color:var(--kind-maven-bd)}
.meta-chip.kind-frontend{color:var(--kind-fe-fg);background:var(--kind-fe-bg);border-color:var(--kind-fe-bd)}
.meta-chip.kind-shell{color:var(--kind-sh-fg);background:var(--kind-sh-bg);border-color:var(--kind-sh-bd)}
.meta-chip.cred-ok{color:var(--ok-text);background:var(--ok-bg);border-color:color-mix(in srgb,var(--ok) 35%,transparent)}
.meta-chip.cred-warn{color:var(--warn-text);background:var(--warn-bg);border-color:color-mix(in srgb,var(--warn) 38%,transparent)}
.branch-pill{color:var(--branch-fg);background:var(--branch-bg);border-color:var(--branch-bd)}
.branch-pill svg{color:var(--accent)}
.mini-avatar{background:var(--mini-av-bg);color:var(--mini-av-fg);border-color:var(--mini-av-bd)}
.dur-pill{color:var(--text-soft);background:var(--chip-bg);border-color:var(--border)}
.op-group{background:var(--op-group-bg);border-color:var(--border)}
.op-btn{color:var(--text-soft);border-right-color:var(--border)}
.op-btn:hover{background:var(--accent-bg);color:var(--accent-text)}
.status-pill{color:var(--muted);background:var(--chip-bg);border-color:var(--border);box-shadow:inset 0 1px 0 var(--rim-light)}
.status-pill.success{color:var(--ok-text);border-color:color-mix(in srgb,var(--ok) 35%,transparent);background:var(--ok-bg)}
.status-pill.failed{color:var(--err-text);border-color:color-mix(in srgb,var(--err) 38%,transparent);background:var(--err-bg)}
.status-pill.running,.status-pill.queued{color:var(--accent-text);border-color:var(--accent-border);background:var(--accent-bg)}
.status-pill.aborted{color:var(--warn-text);border-color:color-mix(in srgb,var(--warn) 36%,transparent);background:var(--warn-bg)}
.status-pill.disabled{color:var(--muted);border-color:var(--border)}
.drawer-backdrop,.modal{background:var(--modal-backdrop)}
.drawer,.modal-panel,.toast{background:var(--glass-drawer);border-color:var(--border-strong);color:var(--text);box-shadow:var(--shadow);backdrop-filter:blur(18px) saturate(1.28);-webkit-backdrop-filter:blur(18px) saturate(1.28)}
.toast{background:var(--toast-bg)}
.log-head{background:var(--log-head-bg);border-bottom-color:var(--border);color:var(--text)}
.log-toolbar{background:var(--log-toolbar-bg);border-bottom-color:var(--border)}
.terminal-wrap,.log-more-bar{background:var(--terminal-bg);color:#cbd5e1}
.fx-wave-bar{background:var(--wave-wrap-bg);border-bottom-color:var(--accent-border)}
.history-item{border-bottom-color:var(--divider)}
.history-item:hover{background:var(--row-hover)}
code{background:var(--chip-bg);color:var(--text)}
mark.hl{background:var(--mark-hl-bg);color:var(--mark-hl-fg)}
.drawer-flow .flow-section{border-bottom-color:var(--divider)}
.drawer-flow .field input,.drawer-flow .field select{background:var(--input-subtle-bg);border-color:transparent;border-bottom-color:var(--border-strong)}
.drawer-flow .field input:focus,.drawer-flow .field select:focus{background:var(--input-bg);border-bottom-color:var(--accent);box-shadow:none}
.drawer-flow textarea.script-area{background:var(--panel-sub-bg);border-color:var(--border);color:var(--text)}
.editor-summary-strip{color:var(--accent-text);background:var(--accent-bg);border-color:var(--accent-border)}
.ssh-target-badge{color:var(--kind-fe-fg);background:var(--kind-fe-bg);border-color:var(--kind-fe-bd)}
.lint-badge.ok{color:var(--ok-text);background:var(--ok-bg);border-color:color-mix(in srgb,var(--ok) 30%,transparent)}
.lint-badge.warn{color:var(--warn-text);background:var(--warn-bg);border-color:color-mix(in srgb,var(--warn) 32%,transparent)}
.lint-badge.danger{color:var(--err-text);background:var(--err-bg);border-color:color-mix(in srgb,var(--err) 34%,transparent)}
.diff-pill.clean{color:var(--muted);background:var(--chip-bg)}
.diff-pill.dirty{color:var(--accent-text);background:var(--accent-bg);border:1px solid var(--accent-border)}
.cred-val.ok{color:var(--ok-text)}
.cred-verify.ok{color:var(--ok-text);background:var(--ok-bg);border-color:color-mix(in srgb,var(--ok) 35%,transparent)}
.cred-verify.err{color:var(--err-text);background:var(--err-bg);border-color:color-mix(in srgb,var(--err) 35%,transparent)}
.cred-verify-badge{background:var(--chip-bg);color:var(--text)}
.cred-hint.ok{color:var(--ok-text);background:var(--ok-bg);border-color:color-mix(in srgb,var(--ok) 28%,transparent)}
.cred-hint.warn{color:var(--warn-text);background:var(--warn-bg);border-color:color-mix(in srgb,var(--warn) 28%,transparent)}
.section-title{color:var(--accent-text)}
.job-name-title,.job-title,.cred-val{color:var(--text)}
.toolbar .toolbar-search{flex:1 1 220px;max-width:380px;min-width:170px;height:34px;margin-left:auto}
.topbar-aurora{display:inline-flex;align-items:center;gap:12px;height:38px;padding:0 14px 0 8px;border-radius:999px;border:1px solid var(--border);background:color-mix(in srgb,var(--glass-card) 82%,transparent);color:var(--text);cursor:pointer;max-width:min(440px,46vw);overflow:hidden;position:relative;backdrop-filter:blur(12px) saturate(1.3);-webkit-backdrop-filter:blur(12px) saturate(1.3);box-shadow:inset 0 1px 0 var(--rim-light);transition:border-color 0.2s ease,box-shadow 0.2s ease,transform 0.16s ease}
.topbar-aurora:hover{border-color:var(--accent-border);box-shadow:0 4px 18px var(--accent-bg),inset 0 1px 0 var(--rim-light);transform:translate3d(0,-1px,0)}
.topbar-aurora:active{transform:scale(0.985)}
.aurora-orb{position:relative;width:22px;height:22px;flex-shrink:0;display:grid;place-items:center}
.aurora-orb-ring{position:absolute;inset:0;border-radius:50%;background:conic-gradient(from 0deg,var(--accent),var(--accent-3),var(--accent-2),var(--accent));-webkit-mask:radial-gradient(farthest-side,transparent calc(100% - 2.2px),#000 calc(100% - 1.5px));mask:radial-gradient(farthest-side,transparent calc(100% - 2.2px),#000 calc(100% - 1.5px));animation:aurora-spin 7.5s linear infinite;will-change:transform}
.topbar-aurora.is-active .aurora-orb-ring{animation-duration:2.2s}
.aurora-orb-core{width:7px;height:7px;border-radius:50%;background:radial-gradient(circle,var(--accent-text),var(--accent-3));box-shadow:0 0 10px var(--accent);animation:anvil-breathe 2.6s ease-in-out infinite}
@keyframes aurora-spin{to{transform:rotate(360deg)}}
.aurora-wave-wrap{position:relative;width:148px;height:24px;overflow:hidden;flex-shrink:1;min-width:72px;-webkit-mask-image:linear-gradient(90deg,transparent,#000 14%,#000 86%,transparent);mask-image:linear-gradient(90deg,transparent,#000 14%,#000 86%,transparent)}
.aurora-wave-svg{position:absolute;top:0;left:0;width:200%;height:100%;display:block;will-change:transform}
.aurora-wave-svg.primary{opacity:0.92;animation:auth-wave-drift 5.4s linear infinite}
.aurora-wave-svg.secondary{opacity:0.46;animation:auth-wave-drift 8.2s linear infinite reverse}
.topbar-aurora.is-active .aurora-wave-svg.primary{animation-duration:2.0s}
.topbar-aurora.is-active .aurora-wave-svg.secondary{animation-duration:3.1s}
.aurora-telemetry{display:flex;flex-direction:column;gap:4px;align-items:flex-end;flex-shrink:0}
.aurora-code{font-size:10px;letter-spacing:0.12em;color:var(--accent-text);line-height:1;font-weight:600;white-space:nowrap}
.aurora-spec{width:76px;height:4px;border-radius:999px;background:var(--track-bg);overflow:hidden;display:flex;position:relative}
.aurora-spec::after{content:"";position:absolute;inset:0;background:linear-gradient(90deg,transparent,rgba(255,255,255,0.42),transparent);animation:anvil-shimmer 2.8s ease-in-out infinite;pointer-events:none}
.aurora-spec-seg{height:100%;transition:width 0.35s ease}
.aurora-spec-seg.ok{background:linear-gradient(90deg,var(--ok),var(--accent-2))}
.aurora-spec-seg.run{background:linear-gradient(90deg,var(--accent),var(--accent-3))}
.aurora-spec-seg.err{background:var(--err)}
.aurora-spec-seg.idle{background:color-mix(in srgb,var(--muted) 35%,transparent)}
@media (max-width:780px){.topbar-aurora{max-width:190px;padding-right:10px;gap:8px}.aurora-telemetry{display:none}.toolbar .toolbar-search{order:10;max-width:100%;flex-basis:100%;margin-left:0}}
@media (prefers-reduced-motion:reduce){.aurora-orb-ring,.aurora-wave-svg,.aurora-spec::after{animation:none !important}}
"#;

const COMPONENT_CSS: &str = r#"
.job-meta-row{display:flex; flex-wrap:wrap; gap:6px}
.meta-chip{font-size:11px;color:var(--text-soft);background:rgba(148,163,184,0.09);border:1px solid rgba(148,163,184,0.12);border-radius:6px;padding:2px 7px;font-family:var(--mono);white-space:nowrap;display:inline-block}
.meta-chip.kind-maven{color:#93c5fd; border-color:rgba(96,165,250,0.25); background:rgba(59,130,246,0.1)}
.meta-chip.kind-frontend{color:#67e8f9; border-color:rgba(34,211,238,0.25); background:rgba(6,182,212,0.1)}
.meta-chip.kind-shell{color:#c4b5fd; border-color:rgba(167,139,250,0.25); background:rgba(139,92,246,0.1)}
.job-last-row{display:flex;align-items:center;justify-content:space-between;font-size:11.5px;color:var(--muted);border-top:1px dashed rgba(148,163,184,0.12);padding-top:9px}
.job-actions{display:flex; align-items:center; gap:6px}
.status-pill{display:inline-flex;align-items:center;gap:6px;font-size:11.5px;font-weight:500;padding:3px 10px 3px 8px;border-radius:999px;border:1px solid var(--border);color:var(--muted);background:rgba(148,163,184,0.08);white-space:nowrap;font-family:var(--mono);font-variant-numeric:tabular-nums;letter-spacing:0.01em}
.status-pill::before{content:"";width:6px;height:6px;border-radius:999px;background:currentColor;opacity:0.72;flex-shrink:0}
.status-pill.success{color:var(--ok-text); border-color:rgba(16,185,129,0.35); background:var(--ok-bg)}
.status-pill.success::before{box-shadow:0 0 6px rgba(16,185,129,0.7); opacity:1}
.status-pill.failed{color:var(--err-text); border-color:rgba(244,63,94,0.38); background:var(--err-bg)}
.status-pill.failed::before{box-shadow:0 0 6px rgba(244,63,94,0.75); opacity:1}
.status-pill.running,.status-pill.queued{color:#7dd3fc; border-color:rgba(56,189,248,0.42); background:var(--accent-bg)}
.status-pill.running::before,.status-pill.queued::before{opacity:1;box-shadow:0 0 7px rgba(56,189,248,0.85);animation:status-pulse 1.6s ease-in-out infinite}
.status-pill.aborted{color:var(--warn-text); border-color:rgba(245,158,11,0.35); background:var(--warn-bg)}
.status-pill.disabled{color:#94a3b8; border-color:rgba(148,163,184,0.2)}
@keyframes status-pulse{0%,100%{transform:scale(1); opacity:1}
50%{transform:scale(0.7); opacity:0.45}
}
.panel{background:var(--surface);border:1px solid var(--border);border-radius:var(--radius);overflow:hidden}
.panel.form-pad{padding:18px; display:flex; flex-direction:column; gap:14px}
.panel-head{padding:13px 16px;border-bottom:1px solid var(--border);display:flex;align-items:center;gap:8px}
.panel-head.flush{padding:0 0 10px}
.two-col{display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:14px}
.users-stack{display:flex; flex-direction:column; gap:14px}
.table-wrap{overflow-x:auto}
.data-table{width:100%; border-collapse:collapse; font-size:13px}
.data-table th{text-align:left;font-weight:500;font-size:11px;letter-spacing:0.04em;color:#94a3b8;padding:10px 14px;border-bottom:1px solid var(--border-strong);background:rgba(11,17,32,0.72);white-space:nowrap}
.data-table th.right,.data-table td.right{text-align:right}
.data-table th.num,.data-table td.num{text-align:right; font-variant-numeric:tabular-nums}
.data-table td{padding:11px 14px;border-bottom:1px solid rgba(148,163,184,0.075);color:var(--text-soft);vertical-align:middle}
.data-table tbody tr{transition:background 0.14s ease,box-shadow 0.14s ease}
.data-table tbody tr:hover{background:rgba(56,189,248,0.055);box-shadow:inset 2px 0 0 var(--accent)}
.data-table tbody tr.is-disabled{opacity:0.56}
.data-table tbody tr.clickable{cursor:pointer}
.data-table tbody tr:last-child td{border-bottom:none}
.table-desc{max-width:340px; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; margin-top:2px}
.row-actions{display:inline-flex; gap:6px; align-items:center}
.jobs-table .col-status{width:132px; white-space:nowrap}
.jobs-table .col-name{min-width:220px; max-width:360px}
.jobs-table .col-view{width:110px; white-space:nowrap}
.jobs-table .col-kind{width:96px; white-space:nowrap}
.jobs-table .col-branch{width:160px; white-space:nowrap}
.jobs-table .col-last{width:132px; white-space:nowrap}
.jobs-table .col-dur{width:88px; white-space:nowrap}
.jobs-table .col-ops{width:204px; white-space:nowrap}
.job-name-title{font-weight:600;color:var(--text);font-size:13.5px;line-height:1.3;letter-spacing:-0.005em;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.meta-chip.view-chip{font-family:var(--sans);font-weight:500;color:#cbd5e1;background:rgba(148,163,184,0.08);border-color:rgba(148,163,184,0.16);padding:2.5px 9px;border-radius:7px}
.branch-cell{display:inline-flex; align-items:center; gap:6px; max-width:100%}
.branch-pill{display:inline-flex;align-items:center;gap:5px;font-size:11.5px;color:#bae6fd;background:rgba(14,116,144,0.14);border:1px solid rgba(56,189,248,0.22);border-radius:6px;padding:2.5px 8px;max-width:140px;overflow:hidden}
.branch-pill svg{flex-shrink:0; opacity:0.8; color:#38bdf8}
.branch-pill span{overflow:hidden; text-overflow:ellipsis; white-space:nowrap}
.last-build-cell{display:flex; flex-direction:column; gap:2px; line-height:1.25}
.last-build-time{font-size:12.5px; color:var(--text-soft); font-variant-numeric:tabular-nums}
.last-build-by{font-size:11px; color:var(--muted)}
.dur-val{font-family:var(--mono);font-size:12px;color:var(--text-soft);font-variant-numeric:tabular-nums}
.btn{display:inline-flex;align-items:center;justify-content:center;gap:5px;border:1px solid var(--border);border-radius:var(--radius-sm);padding:7px 13px;font-size:13px;font-weight:500;cursor:pointer;color:var(--text);background:rgba(30,41,59,0.7);transition:all 0.14s;white-space:nowrap}
.btn:hover{background:rgba(51,65,85,0.85); border-color:var(--border-strong)}
.btn:disabled{opacity:0.5; cursor:not-allowed}
.btn.lg{padding:10px 16px; font-size:14px}
.btn.sm{padding:5px 10px; font-size:12px}
.btn.xs{padding:3px 8px; font-size:11.5px; border-radius:6px}
.btn.primary{background:linear-gradient(135deg,var(--accent),var(--accent-2));color:#031018;font-weight:600;border:none}
.btn.primary:hover{filter:brightness(1.08)}
.btn.ghost{background:transparent; color:var(--text-soft)}
.btn.ghost:hover{background:rgba(148,163,184,0.1); color:var(--text)}
.btn.danger{background:var(--err-bg); color:var(--err-text); border-color:rgba(244,63,94,0.38)}
.btn.danger:hover{background:rgba(244,63,94,0.24)}
.btn.warn{background:var(--warn-bg); color:var(--warn-text); border-color:rgba(245,158,11,0.55); font-weight:600}
.btn.warn:hover{background:rgba(245,158,11,0.25)}
.icon-btn{width:30px;height:30px;border-radius:7px;border:1px solid transparent;background:transparent;color:var(--muted);display:grid;place-items:center;cursor:pointer;flex-shrink:0}
.icon-btn:hover{background:rgba(148,163,184,0.12); color:var(--text)}
input,select,textarea{width:100%;background:rgba(7,11,20,0.82);border:1px solid var(--border);border-radius:var(--radius-sm);padding:8px 11px;color:var(--text);font-size:13px;font-family:var(--sans);outline:none;transition:border-color 0.14s,box-shadow 0.14s}
input:focus,select:focus,textarea:focus{border-color:rgba(56,189,248,0.55);box-shadow:0 0 0 3px rgba(56,189,248,0.1)}
textarea.code-input{font-family:var(--mono); font-size:12.5px; line-height:1.5; resize:vertical}
.field{display:flex; flex-direction:column; gap:5px}
.field > label{font-size:12px; color:var(--muted)}
.switch-row{display:flex;align-items:center;gap:8px;font-size:13px;color:var(--text-soft);cursor:pointer}
.switch-row.compact{padding-top:4px; font-size:12.5px}
.switch-row input[type="checkbox"],.chip-toggle input[type="checkbox"],.chk-dark{appearance:none;-webkit-appearance:none;width:16px;height:16px;border-radius:5px;border:1.5px solid #475569;background:#0f172a;display:inline-grid;place-items:center;cursor:pointer;flex-shrink:0;transition:background 0.14s,border-color 0.14s;padding:0;margin:0}
.switch-row input[type="checkbox"]:hover,.chip-toggle input[type="checkbox"]:hover,.chk-dark:hover{border-color:var(--accent)}
.switch-row input[type="checkbox"]:checked,.chip-toggle input[type="checkbox"]:checked,.chk-dark:checked{background:linear-gradient(135deg,var(--accent),var(--accent-2));border-color:transparent}
.switch-row input[type="checkbox"]:checked::after,.chip-toggle input[type="checkbox"]:checked::after,.chk-dark:checked::after{content:"";width:5px;height:9px;border:solid #041019;border-width:0 2px 2px 0;transform:rotate(42deg) translateY(-1px)}
.chip-toggle input[type="checkbox"]{width:14px; height:14px; border-radius:4px}
.chip-toggle input[type="checkbox"]:checked::after{width:4px; height:7px}
.checks-row{display:flex; gap:16px; flex-wrap:wrap}
.quick-chips{display:flex; flex-wrap:wrap; gap:5px; margin-top:4px}
.quick-chip{font-size:11px;padding:2px 8px;border-radius:999px;border:1px solid var(--border);background:rgba(16,24,40,0.72);color:var(--muted);cursor:pointer}
.quick-chip:hover,.quick-chip.active{color:var(--accent-2); border-color:rgba(56,189,248,0.45); background:var(--accent-bg)}
.channel-picker{display:flex; flex-wrap:wrap; gap:8px}
.channel-opt{display:inline-flex;align-items:center;gap:7px;padding:6px 10px;border-radius:8px;border:1px solid var(--border);background:rgba(7,11,20,0.7);font-size:12.5px;color:var(--text-soft);cursor:pointer}
.channel-opt:hover{border-color:rgba(56,189,248,0.4)}
.views-list{display:flex; flex-direction:column; gap:8px}
.view-rename-row{display:grid;grid-template-columns:1fr 70px auto auto;gap:8px;align-items:center}
.batch-bar{display:flex; gap:8px; align-items:center}
.batch-bar input{flex:1}
.batch-jobs-list{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:6px;max-height:360px;overflow-y:auto;padding:2px}
.batch-job-item{display:flex;align-items:center;gap:8px;padding:7px 10px;border-radius:8px;border:1px solid var(--border);background:rgba(7,11,20,0.6);font-size:12.5px;cursor:pointer}
.batch-job-item:hover{border-color:rgba(56,189,248,0.35)}
.batch-job-name{flex:1; overflow:hidden; text-overflow:ellipsis; white-space:nowrap}
.meta-chip.editable{cursor:pointer; transition:border-color 0.14s,color 0.14s}
.meta-chip.editable:hover{border-color:var(--accent); color:var(--accent-2)}
.form-grid{display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:12px}
.form-grid.three{grid-template-columns:repeat(3,minmax(0,1fr))}
.form-grid .full{grid-column:1 / -1}
.form-actions{display:flex; justify-content:flex-end; gap:8px}
.drawer-backdrop{position:fixed;inset:0;z-index:40;background:rgba(2,6,16,0.68);backdrop-filter:blur(4px);display:flex;justify-content:flex-end}
.drawer{width:min(560px,100vw);height:100vh;background:#0c1322;border-left:1px solid var(--border-strong);box-shadow:var(--shadow);display:flex;flex-direction:column;animation:slideIn 0.18s ease-out}
.drawer.wide{width:min(760px,100vw)}
@keyframes slideIn{from{transform:translateX(28px); opacity:0.6}
to{transform:translateX(0); opacity:1}
}
.drawer-head,.drawer-foot{padding:15px 20px;border-bottom:1px solid var(--border);display:flex;align-items:center;gap:10px}
.drawer-foot{border-bottom:none; border-top:1px solid var(--border); justify-content:flex-end}
.drawer-body{flex:1; overflow-y:auto; padding:18px 20px; display:flex; flex-direction:column; gap:18px}
.drawer-body.flush{padding:0; gap:0}
.form-section{display:flex; flex-direction:column; gap:10px; padding-bottom:16px; border-bottom:1px solid rgba(148,163,184,0.1)}
.form-section:last-child{border-bottom:none; padding-bottom:0}
.section-title{font-size:12px; font-weight:600; color:var(--accent-2); letter-spacing:0.04em; text-transform:uppercase}
.section-title-row{display:flex; align-items:center; justify-content:space-between}
.params-editor{display:flex; flex-direction:column; gap:8px}
.param-row{display:grid; grid-template-columns:1fr 1fr 1.2fr 30px; gap:8px; align-items:center}
.history-list{display:flex; flex-direction:column}
.history-item{display:flex;align-items:center;gap:12px;padding:13px 18px;border-bottom:1px solid rgba(148,163,184,0.09);cursor:pointer;transition:background 0.12s}
.history-item:hover{background:rgba(56,189,248,0.06)}
.history-main{flex:1; min-width:0}
.history-title{display:flex; align-items:center; gap:8px; font-weight:600; font-size:13px}
.history-meta{font-size:11.5px; color:var(--muted); margin-top:3px; overflow:hidden; text-overflow:ellipsis; white-space:nowrap}
.modal{position:fixed;inset:0;z-index:50;background:rgba(2,6,16,0.72);backdrop-filter:blur(5px);display:grid;place-items:center;padding:18px}
.modal-panel{width:100%;max-width:560px;max-height:92vh;background:#0c1322;border:1px solid var(--border-strong);border-radius:14px;box-shadow:var(--shadow);display:flex;flex-direction:column;overflow:hidden}
.modal-panel.xs{max-width:400px}
.modal-panel.sm{max-width:490px}
.modal-head,.modal-foot{padding:14px 18px;border-bottom:1px solid var(--border);display:flex;align-items:center;gap:10px}
.modal-foot{border-bottom:none; border-top:1px solid var(--border); justify-content:flex-end}
.modal-body{padding:16px 18px; overflow-y:auto; display:flex; flex-direction:column; gap:12px}
.params-inputs{display:flex; flex-direction:column; gap:10px}
.modal-panel.log-panel{max-width:1180px; height:86vh}
.modal-panel.log-panel.fullscreen{max-width:100vw; width:100vw; height:100vh; max-height:100vh; border-radius:0; border:none}
.log-head{padding:12px 16px;background:#0b1120;border-bottom:1px solid var(--border);display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap}
.log-head-left{display:flex; align-items:center; gap:10px; min-width:0; flex-wrap:wrap}
.log-title{font-size:14px; font-family:var(--mono)}
.log-head-actions{display:flex; align-items:center; gap:6px}
.log-toolbar{padding:8px 16px;background:#090e1a;border-bottom:1px solid var(--border);display:flex;align-items:center;gap:10px;flex-wrap:wrap}
.log-search{display:flex;align-items:center;gap:6px;background:rgba(16,24,40,0.85);border:1px solid var(--border);border-radius:7px;padding:0 9px;height:29px;width:min(290px,100%);color:var(--muted)}
.log-search input{border:none; background:transparent; padding:0; font-size:12px; box-shadow:none}
.chip-toggle{display:inline-flex;align-items:center;gap:5px;font-size:12px;color:var(--text-soft);padding:4px 9px;border-radius:6px;border:1px solid var(--border);cursor:pointer;user-select:none}
.chip-toggle input{width:13px; height:13px; accent-color:var(--accent); margin:0}
.terminal-wrap{flex:1;overflow:auto;background:#040812;padding:8px 0;font-family:var(--mono);font-size:12.5px;line-height:1.55;color:#cbd5e1}
.log-line{display:flex;padding:0 14px 0 0;min-height:19px}
.log-line:hover{background:rgba(148,163,184,0.06)}
.log-line.is-error{background:rgba(244,63,94,0.11)}
.log-line.is-warn{background:rgba(245,158,11,0.08)}
.log-ln{width:52px;flex-shrink:0;text-align:right;padding-right:12px;color:#475569;user-select:none;font-size:11.5px}
.log-txt{white-space:pre-wrap; word-break:break-word; flex:1}
.log-empty{padding:36px; text-align:center; color:var(--muted)}
.log-more-bar{display:flex;align-items:center;gap:8px;padding:7px 12px;margin-bottom:6px;background:rgba(15,23,42,0.85);border-bottom:1px solid var(--border);position:sticky;top:0;z-index:2}
.fx-wave-mini,.fx-wave-bar{overflow:hidden;-webkit-mask-image:linear-gradient(90deg,transparent,#000 12%,#000 88%,transparent);mask-image:linear-gradient(90deg,transparent,#000 12%,#000 88%,transparent)}
.fx-wave-mini{height:14px; margin-top:4px; opacity:0.9}
.fx-wave-bar{height:10px; background:rgba(7,11,20,0.72); border-bottom:1px solid rgba(56,189,248,0.18)}
.view-chips-cell{display:flex; flex-wrap:wrap; gap:4px; align-items:center}
.quick-chip.active{color:#7dd3fc;border-color:rgba(56,189,248,0.55);background:rgba(14,165,233,0.16)}
.chain-bar{display:flex;align-items:center;gap:0;padding:6px 8px;border-radius:9px;background:rgba(7,11,20,0.45);border:1px solid rgba(148,163,184,0.12);overflow:hidden}
.chain-node{display:inline-flex;align-items:center;gap:4px;font-size:11px;font-family:var(--mono);color:#cbd5e1;padding:1.5px 6px;border-radius:6px;background:rgba(148,163,184,0.08);border:1px solid rgba(148,163,184,0.14);white-space:nowrap;flex-shrink:0}
.chain-dot{width:5px;height:5px;border-radius:999px;background:#64748b;flex-shrink:0}
.chain-link{flex:1;min-width:10px;max-width:28px;height:1.5px;margin:0 3px;border-radius:999px;background:linear-gradient(90deg,rgba(148,163,184,0.25),rgba(56,189,248,0.35),rgba(148,163,184,0.25));position:relative;overflow:hidden}
.chain-bar.success .chain-dot{background:#34d399; box-shadow:0 0 6px rgba(16,185,129,0.65)}
.chain-bar.success .chain-link{background:linear-gradient(90deg,rgba(16,185,129,0.28),rgba(52,211,153,0.55))}
.chain-bar.failed .chain-dot{background:#fb7185; box-shadow:0 0 6px rgba(244,63,94,0.65)}
.chain-bar.failed .chain-link{background:linear-gradient(90deg,rgba(244,63,94,0.28),rgba(251,113,133,0.55))}
.chain-bar.running .chain-dot,.chain-bar.queued .chain-dot{background:#38bdf8; box-shadow:0 0 7px rgba(56,189,248,0.85)}
.chain-bar.running .chain-link::after,.chain-bar.queued .chain-link::after{content:"";position:absolute;inset:0;background:linear-gradient(90deg,transparent,#38bdf8,transparent);animation:chain-flow 1.3s linear infinite}
@keyframes chain-flow{from{transform:translateX(-100%)}
to{transform:translateX(100%)}
}
mark.hl{background:rgba(245,158,11,0.35); color:#fef08a; border-radius:2px; padding:0 1px}
.import-result{background:rgba(7,11,20,0.72);border:1px solid var(--border);border-radius:9px;padding:12px;font-size:12.5px;display:flex;flex-direction:column;gap:6px}
.meta-chip.cred-ok{color:#34d399;border-color:rgba(16,185,129,0.35);background:rgba(16,185,129,0.1)}
.meta-chip.cred-warn{color:#fbbf24;border-color:rgba(245,158,11,0.38);background:rgba(245,158,11,0.1)}
.cred-summary{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:10px;margin-bottom:12px;padding:10px 12px;border-radius:10px;background:rgba(7,11,20,0.52);border:1px solid var(--border)}
.cred-item{display:flex;flex-direction:column;gap:3px;min-width:0}
.cred-label{font-size:11px;color:var(--muted)}
.cred-val{font-size:13px;font-weight:600;color:var(--text);overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.cred-val.ok{color:#34d399}
.cred-verify{margin-top:10px;padding:9px 12px;border-radius:9px;font-size:12.5px;display:flex;flex-wrap:wrap;align-items:center;gap:8px;border:1px solid var(--border)}
.cred-verify.ok{background:rgba(16,185,129,0.1);border-color:rgba(16,185,129,0.35);color:#a7f3d0}
.cred-verify.err{background:rgba(244,63,94,0.1);border-color:rgba(244,63,94,0.35);color:#fecdd3}
.cred-verify-badge{font-weight:600;font-size:11.5px;padding:2px 7px;border-radius:999px;background:rgba(255,255,255,0.08)}
.cred-hint{margin-top:5px;font-size:12px;padding:5px 9px;border-radius:7px;border:1px solid transparent}
.cred-hint.ok{color:#6ee7b7;background:rgba(16,185,129,0.08);border-color:rgba(16,185,129,0.28)}
.cred-hint.warn{color:#fcd34d;background:rgba(245,158,11,0.08);border-color:rgba(245,158,11,0.28)}
.empty-state{grid-column:1 / -1;text-align:center;padding:48px 20px;color:var(--muted);border:1px dashed var(--border-strong);border-radius:var(--radius);background:rgba(16,24,40,0.35)}
.toast-stack{position:fixed;right:20px;bottom:20px;z-index:80;display:flex;flex-direction:column;gap:8px}
.toast{background:#131c31;border:1px solid var(--border-strong);border-left:3px solid var(--accent);color:var(--text);padding:10px 14px;border-radius:9px;font-size:13px;box-shadow:var(--shadow);max-width:340px}
.toast.ok{border-left-color:var(--ok)}
.toast.err{border-left-color:var(--err)}
.mobile-only{display:none}
@media (max-width:980px){.kpi-strip{grid-template-columns:repeat(2,minmax(0,1fr))}
.two-col{grid-template-columns:1fr}
.form-grid.three{grid-template-columns:1fr}
.cred-summary{grid-template-columns:1fr}
}
@media (max-width:780px){.mobile-only{display:grid}
.sidebar{position:fixed; left:-260px; transition:left 0.2s ease}
.sidebar.open{left:0; box-shadow:var(--shadow)}
.kpi-strip{grid-template-columns:1fr 1fr}
.form-grid{grid-template-columns:1fr}
.param-row{grid-template-columns:1fr 1fr}
.content{padding:14px}
.topbar{padding:8px 12px; height:auto; flex-wrap:wrap}
.live-chip{display:none}
.search-box{order:3; width:100%; flex-basis:100%}
kbd{display:none}
}
@keyframes anvil-enter{from{opacity:0;transform:translate3d(0,8px,0)}to{opacity:1;transform:translate3d(0,0,0)}}
@keyframes anvil-pop{from{opacity:0;transform:scale(0.97) translate3d(0,6px,0)}to{opacity:1;transform:scale(1) translate3d(0,0,0)}}
@keyframes anvil-shimmer{0%{transform:translate3d(-120%,0,0)}100%{transform:translate3d(220%,0,0)}}
@keyframes anvil-breathe{0%,100%{opacity:1;transform:scale(1)}50%{opacity:0.62;transform:scale(0.86)}}
@keyframes anvil-bar-flow{0%{transform:translate3d(-110%,0,0)}100%{transform:translate3d(180%,0,0)}}
.kpi-card::before{content:"";position:absolute;inset:0 0 auto 0;height:3px;background:rgba(148,163,184,0.22)}
.kpi-card.accent::before{background:rgba(56,189,248,0.22)}
.kpi-card.ok::before{background:rgba(16,185,129,0.22)}
.kpi-card.err::before{background:rgba(244,63,94,0.22)}
.kpi-card::after{content:"";position:absolute;top:0;left:0;width:62%;height:3px;border-radius:999px;background:linear-gradient(90deg,transparent,rgba(148,163,184,0.92),transparent);animation:anvil-bar-flow 2.8s ease-in-out infinite;will-change:transform}
.kpi-card.accent::after{background:linear-gradient(90deg,transparent,var(--accent),var(--accent-2),transparent);animation-duration:2.1s}
.kpi-card.ok::after{background:linear-gradient(90deg,transparent,var(--ok),#34d399,transparent);animation-duration:2.5s}
.kpi-card.err::after{background:linear-gradient(90deg,transparent,var(--err),#fb7185,transparent);animation-duration:2.3s}
.select-sm{padding:0 12px;line-height:32px}
.kpi-card,.job-card,.panel,.history-item,.empty-state{animation:anvil-enter 0.34s cubic-bezier(0.22,1,0.36,1) both}
.kpi-card:nth-child(2),.job-card:nth-child(2),.history-item:nth-child(2){animation-delay:35ms}
.kpi-card:nth-child(3),.job-card:nth-child(3),.history-item:nth-child(3){animation-delay:70ms}
.kpi-card:nth-child(4),.job-card:nth-child(4),.history-item:nth-child(4){animation-delay:105ms}
.job-card:nth-child(5),.history-item:nth-child(5){animation-delay:130ms}
.job-card:nth-child(6),.history-item:nth-child(6){animation-delay:155ms}
.job-card:nth-child(n+7),.history-item:nth-child(n+7){animation-delay:180ms}
.data-table tbody tr{animation:anvil-enter 0.26s cubic-bezier(0.22,1,0.36,1) both}
.data-table tbody tr:nth-child(2){animation-delay:18ms}
.data-table tbody tr:nth-child(3){animation-delay:36ms}
.data-table tbody tr:nth-child(4){animation-delay:54ms}
.data-table tbody tr:nth-child(5){animation-delay:72ms}
.data-table tbody tr:nth-child(n+6){animation-delay:90ms}
.modal-panel,.toast{animation:anvil-pop 0.22s cubic-bezier(0.22,1,0.36,1) both}
.collapse-body{animation:anvil-enter 0.2s ease-out both}
.progress-fill,.status-pill.running,.status-pill.queued{position:relative;overflow:hidden}
.progress-fill::after,.status-pill.running::after,.status-pill.queued::after{content:"";position:absolute;inset:0;background:linear-gradient(90deg,transparent,rgba(255,255,255,0.28),transparent);animation:anvil-shimmer 2.1s ease-in-out infinite;pointer-events:none}
.kpi-card{transition:transform 0.18s cubic-bezier(0.22,1,0.36,1),border-color 0.2s ease,box-shadow 0.2s ease}
.kpi-card:hover{transform:translate3d(0,-2px,0);border-color:rgba(56,189,248,0.32)}
.kpi-card:hover::after{opacity:1}
.dot.ok{animation:anvil-breathe 2.6s ease-in-out infinite}
.logo-mark{transition:transform 0.22s cubic-bezier(0.22,1,0.36,1),box-shadow 0.22s ease}
.logo-mark:hover{transform:translate3d(0,-1px,0) scale(1.04);box-shadow:0 0 18px rgba(56,189,248,0.28)}
.status-pill{box-shadow:inset 0 1px 0 rgba(255,255,255,0.08);transition:transform 0.16s ease,border-color 0.18s ease,box-shadow 0.18s ease}
.status-pill.success{box-shadow:inset 0 1px 0 rgba(16,185,129,0.22),0 0 0 1px rgba(16,185,129,0.08)}
.status-pill.failed{box-shadow:inset 0 1px 0 rgba(244,63,94,0.22),0 0 10px rgba(244,63,94,0.1)}
.status-pill.running,.status-pill.queued{box-shadow:inset 0 1px 0 rgba(56,189,248,0.24),0 0 12px rgba(56,189,248,0.14)}
.data-table tbody tr:hover .status-pill{transform:translate3d(1px,0,0)}
.data-table tbody tr:hover .job-name-title{color:var(--accent-2)}
.data-table tbody tr:hover{box-shadow:inset 3px 0 0 var(--accent)}
.job-card{transition:transform 0.2s cubic-bezier(0.22,1,0.36,1),border-color 0.2s ease,background 0.2s ease,box-shadow 0.2s ease}
.job-card:hover{transform:translate3d(0,-2px,0);box-shadow:0 12px 28px rgba(0,0,0,0.24)}
.job-card:active{transform:translate3d(0,0,0) scale(0.994)}
.nav-item{position:relative}
.nav-item.active::before{content:"";position:absolute;left:0;top:7px;bottom:7px;width:2.5px;border-radius:999px;background:linear-gradient(180deg,var(--accent),var(--accent-2));box-shadow:0 0 8px rgba(56,189,248,0.55)}
.nav-item:hover svg,.collapse-head:hover svg{transform:translate3d(1px,0,0)}
.nav-item svg,.collapse-head svg{transition:transform 0.16s ease}
.btn,.pill-tab,.seg-btn,.quick-chip{transition:transform 0.14s cubic-bezier(0.22,1,0.36,1),background 0.16s ease,border-color 0.16s ease,color 0.16s ease,box-shadow 0.16s ease}
.btn:active:not(:disabled),.pill-tab:active,.seg-btn:active,.quick-chip:active{transform:scale(0.96)}
.btn.primary:hover:not(:disabled){box-shadow:0 6px 18px rgba(56,189,248,0.28)}
.pill-tab.active{box-shadow:0 0 0 1px rgba(56,189,248,0.22),0 4px 12px rgba(56,189,248,0.12)}
@media (prefers-reduced-motion:reduce){.kpi-card,.kpi-card::after,.job-card,.panel,.history-item,.empty-state,.data-table tbody tr,.modal-panel,.toast,.collapse-body,.dot.ok,.progress-fill::after,.status-pill.running::after,.status-pill.queued::after{animation:none !important;transition:none !important;transform:none !important}}
.st-num{font-weight:700;opacity:0.92;padding-right:4px;margin-right:1px;border-right:1px solid currentColor}
.job-name-cell{display:flex;align-items:center;gap:9px;min-width:0}
.job-name-stack{display:flex;flex-direction:column;min-width:0}
.kind-dot{width:7px;height:7px;border-radius:999px;flex-shrink:0;background:var(--muted);box-shadow:0 0 0 3px rgba(148,163,184,0.12)}
.kind-dot.maven{background:#60a5fa;box-shadow:0 0 0 3px rgba(59,130,246,0.16)}
.kind-dot.frontend{background:#22d3ee;box-shadow:0 0 0 3px rgba(6,182,212,0.16)}
.kind-dot.shell{background:#a78bfa;box-shadow:0 0 0 3px rgba(139,92,246,0.16)}
.meta-chip.view-chip{display:inline-flex;align-items:center;gap:2px}
.view-hash{opacity:0.55;font-family:var(--mono);font-size:10.5px}
.last-build-time{display:inline-flex;align-items:center;gap:4px;font-size:12px;color:var(--text-soft)}
.last-build-time svg{opacity:0.65;flex-shrink:0}
.last-build-by{display:inline-flex;align-items:center;gap:5px;font-size:11px;color:var(--muted)}
.mini-avatar{width:15px;height:15px;border-radius:999px;display:inline-grid;place-items:center;font-size:9.5px;font-weight:700;background:rgba(56,189,248,0.16);color:#7dd3fc;border:1px solid rgba(56,189,248,0.28);flex-shrink:0}
.dur-pill{display:inline-flex;align-items:center;justify-content:center;font-family:var(--mono);font-size:11.5px;font-variant-numeric:tabular-nums;color:var(--text-soft);padding:2px 8px;border-radius:6px;background:rgba(148,163,184,0.08);border:1px solid rgba(148,163,184,0.16);white-space:nowrap}
.op-group{display:inline-flex;align-items:center;border:1px solid var(--border);border-radius:7px;overflow:hidden;background:rgba(15,23,42,0.35)}
.op-btn{border:none;border-right:1px solid var(--border);background:transparent;color:var(--text-soft);font-size:11.5px;font-weight:500;padding:4px 8px;cursor:pointer;white-space:nowrap;transition:background 0.14s ease,color 0.14s ease}
.op-btn:last-child{border-right:none}
.op-btn:hover{background:rgba(56,189,248,0.12);color:var(--accent-2)}
.op-btn:active{transform:scale(0.95)}
"#;
