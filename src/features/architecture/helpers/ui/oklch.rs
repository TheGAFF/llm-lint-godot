use crate::{
    features::configuration::helpers::ui::{BUTTON_COLOR, ResolvedButtonOklch},
    shared::{helpers::issue, models::Diagnostic},
};

#[must_use]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct RecordedButtonFill {
    pub path: String,
    pub line: usize,
    pub column: usize,
    pub item: String,
    pub rgba: Rgba,
    pub oklch: Oklch,
}

impl Rgba {
    pub const fn new(r: f64, g: f64, b: f64, a: f64) -> Self {
        Self { r, g, b, a }
    }

    pub fn from_u8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r: f64::from(r) / 255.0,
            g: f64::from(g) / 255.0,
            b: f64::from(b) / 255.0,
            a: f64::from(a) / 255.0,
        }
    }

    pub fn clamped(self) -> Self {
        Self {
            r: self.r.clamp(0.0, 1.0),
            g: self.g.clamp(0.0, 1.0),
            b: self.b.clamp(0.0, 1.0),
            a: self.a.clamp(0.0, 1.0),
        }
    }

    pub fn lightened(self, amount: f64) -> Self {
        Self {
            r: self.r + (1.0 - self.r) * amount,
            g: self.g + (1.0 - self.g) * amount,
            b: self.b + (1.0 - self.b) * amount,
            a: self.a,
        }
        .clamped()
    }

    pub fn darkened(self, amount: f64) -> Self {
        let scale = 1.0 - amount;
        Self {
            r: self.r * scale,
            g: self.g * scale,
            b: self.b * scale,
            a: self.a,
        }
        .clamped()
    }

    pub fn lerp(self, other: Self, weight: f64) -> Self {
        Self {
            r: self.r + (other.r - self.r) * weight,
            g: self.g + (other.g - self.g) * weight,
            b: self.b + (other.b - self.b) * weight,
            a: self.a + (other.a - self.a) * weight,
        }
        .clamped()
    }

    pub fn inverted(self) -> Self {
        Self {
            r: 1.0 - self.r,
            g: 1.0 - self.g,
            b: 1.0 - self.b,
            a: self.a,
        }
        .clamped()
    }

    pub fn to_oklch(self) -> Oklch {
        srgb_to_oklch(self.r, self.g, self.b)
    }

    pub fn over(self, backdrop: Self) -> Self {
        let src_a = self.a.clamp(0.0, 1.0);
        let dst_a = backdrop.a.clamp(0.0, 1.0);
        let out_a = src_a + dst_a * (1.0 - src_a);
        if out_a <= 1e-9 {
            return Self::new(0.0, 0.0, 0.0, 0.0);
        }
        let inv_dst = dst_a * (1.0 - src_a);
        Self {
            r: (self.r * src_a + backdrop.r * inv_dst) / out_a,
            g: (self.g * src_a + backdrop.g * inv_dst) / out_a,
            b: (self.b * src_a + backdrop.b * inv_dst) / out_a,
            a: out_a,
        }
        .clamped()
    }

    pub fn relative_luminance(self) -> f64 {
        0.2126 * srgb_to_linear(self.r)
            + 0.7152 * srgb_to_linear(self.g)
            + 0.0722 * srgb_to_linear(self.b)
    }

    pub fn to_hex(self) -> String {
        let r = (self.r.clamp(0.0, 1.0) * 255.0).round() as u8;
        let g = (self.g.clamp(0.0, 1.0) * 255.0).round() as u8;
        let b = (self.b.clamp(0.0, 1.0) * 255.0).round() as u8;
        let a = (self.a.clamp(0.0, 1.0) * 255.0).round() as u8;
        if a == 255 {
            format!("#{r:02x}{g:02x}{b:02x}")
        } else {
            format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
        }
    }
}

pub fn srgb_to_linear(channel: f64) -> f64 {
    let clamped = channel.clamp(0.0, 1.0);
    if clamped <= 0.04045 {
        clamped / 12.92
    } else {
        ((clamped + 0.055) / 1.055).powf(2.4)
    }
}

pub fn linear_to_srgb(channel: f64) -> f64 {
    let clamped = channel.clamp(0.0, 1.0);
    if clamped <= 0.003_130_8 {
        12.92 * clamped
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    }
}

pub fn wcag_contrast_ratio(fg: Rgba, bg: Rgba) -> f64 {
    let effective_fg = if fg.a < 1.0 - 1e-6 { fg.over(bg) } else { fg };
    let l1 = effective_fg.relative_luminance();
    let l2 = bg.relative_luminance();
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

pub fn srgb_to_oklab(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let rl = srgb_to_linear(r);
    let gl = srgb_to_linear(g);
    let bl = srgb_to_linear(b);
    let l = 0.412_221_470_8 * rl + 0.536_332_536_3 * gl + 0.051_445_992_9 * bl;
    let m = 0.211_903_498_2 * rl + 0.680_699_545_1 * gl + 0.107_396_956_6 * bl;
    let s = 0.088_302_461_9 * rl + 0.281_718_837_6 * gl + 0.629_978_700_5 * bl;
    let l_ = l.cbrt();
    let m_ = m.cbrt();
    let s_ = s.cbrt();
    let ok_l = 0.210_454_255_3 * l_ + 0.793_617_785_0 * m_ - 0.004_072_046_8 * s_;
    let ok_a = 1.977_998_495_1 * l_ - 2.428_592_205_0 * m_ + 0.450_593_709_9 * s_;
    let ok_b = 0.025_904_037_1 * l_ + 0.782_771_766_2 * m_ - 0.808_675_766_0 * s_;
    (ok_l, ok_a, ok_b)
}

pub fn oklab_to_linear_srgb(ok_l: f64, ok_a: f64, ok_b: f64) -> (f64, f64, f64) {
    let l_ = ok_l + 0.396_337_777_4 * ok_a + 0.215_803_757_3 * ok_b;
    let m_ = ok_l - 0.105_561_345_8 * ok_a - 0.063_854_172_8 * ok_b;
    let s_ = ok_l - 0.089_484_177_5 * ok_a - 1.291_485_548_0 * ok_b;
    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;
    let r = 4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s;
    let g = -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s;
    let b = -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s;
    (r, g, b)
}

pub fn srgb_to_oklch(r: f64, g: f64, b: f64) -> Oklch {
    let (l, a, b_val) = srgb_to_oklab(r, g, b);
    let c = a.hypot(b_val);
    let h = if c < 1e-7 {
        0.0
    } else {
        b_val.atan2(a).to_degrees().rem_euclid(360.0)
    };
    Oklch { l, c, h }
}

pub fn oklch_to_rgba(oklch: Oklch, alpha: f64) -> Rgba {
    let rad = oklch.h.to_radians();
    let (rl, gl, bl) = oklab_to_linear_srgb(oklch.l, oklch.c * rad.cos(), oklch.c * rad.sin());
    Rgba::new(
        linear_to_srgb(rl),
        linear_to_srgb(gl),
        linear_to_srgb(bl),
        alpha,
    )
    .clamped()
}

pub fn max_srgb_chroma(l: f64, h_deg: f64) -> f64 {
    if l <= 0.0 || l >= 1.0 {
        return 0.0;
    }
    let rad = h_deg.to_radians();
    let cos_h = rad.cos();
    let sin_h = rad.sin();
    let mut lo = 0.0_f64;
    let mut hi = 0.5_f64;
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        let (r, g, b) = oklab_to_linear_srgb(l, mid * cos_h, mid * sin_h);
        if (-1e-6..=1.0 + 1e-6).contains(&r)
            && (-1e-6..=1.0 + 1e-6).contains(&g)
            && (-1e-6..=1.0 + 1e-6).contains(&b)
        {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

pub fn gamut_fraction(oklch: Oklch) -> f64 {
    let max_c = max_srgb_chroma(oklch.l, oklch.h);
    if max_c <= 1e-7 {
        0.0
    } else {
        (oklch.c / max_c).clamp(0.0, 1.0)
    }
}

pub fn hue_distance_deg(h1: f64, h2: f64) -> f64 {
    let diff = (h1 - h2).rem_euclid(360.0);
    diff.min(360.0 - diff)
}

pub fn colors_match(a: Rgba, b: Rgba) -> bool {
    const TOL: f64 = 1.0 / 255.0 + 1e-4;
    (a.r - b.r).abs() <= TOL && (a.g - b.g).abs() <= TOL && (a.b - b.b).abs() <= TOL
}

pub fn parse_hex_color(raw: &str) -> Option<Rgba> {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    let bytes = hex.as_bytes();
    match bytes.len() {
        3 => Some(Rgba::from_u8(
            expand_nibble(bytes[0])?,
            expand_nibble(bytes[1])?,
            expand_nibble(bytes[2])?,
            255,
        )),
        4 => Some(Rgba::from_u8(
            expand_nibble(bytes[0])?,
            expand_nibble(bytes[1])?,
            expand_nibble(bytes[2])?,
            expand_nibble(bytes[3])?,
        )),
        6 => Some(Rgba::from_u8(
            parse_hex_byte(bytes[0], bytes[1])?,
            parse_hex_byte(bytes[2], bytes[3])?,
            parse_hex_byte(bytes[4], bytes[5])?,
            255,
        )),
        8 => Some(Rgba::from_u8(
            parse_hex_byte(bytes[0], bytes[1])?,
            parse_hex_byte(bytes[2], bytes[3])?,
            parse_hex_byte(bytes[4], bytes[5])?,
            parse_hex_byte(bytes[6], bytes[7])?,
        )),
        _ => None,
    }
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn expand_nibble(byte: u8) -> Option<u8> {
    let n = hex_nibble(byte)?;
    Some((n << 4) | n)
}

fn parse_hex_byte(hi: u8, lo: u8) -> Option<u8> {
    Some((hex_nibble(hi)? << 4) | hex_nibble(lo)?)
}

pub fn from_hsv(h: f64, s: f64, v: f64, a: f64) -> Rgba {
    let h = h.rem_euclid(1.0) * 6.0;
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let i = h.floor() as i32;
    let f = h - f64::from(i);
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    Rgba::new(r, g, b, a).clamped()
}

pub fn from_ok_hsl(h: f64, s: f64, l: f64, a: f64) -> Rgba {
    let h_deg = h.rem_euclid(1.0) * 360.0;
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    let c = s * max_srgb_chroma(l, h_deg);
    oklch_to_rgba(Oklch { l, c, h: h_deg }, a)
}

pub fn named_godot_color(name: &str) -> Option<Rgba> {
    let hex = match name {
        "WHITE" => "#ffffff",
        "BLACK" => "#000000",
        "TRANSPARENT" => "#00000000",
        "RED" => "#ff0000",
        "GREEN" => "#00ff00",
        "BLUE" => "#0000ff",
        "YELLOW" => "#ffff00",
        "CYAN" | "AQUA" => "#00ffff",
        "MAGENTA" | "FUCHSIA" => "#ff00ff",
        "GRAY" | "GREY" => "#bebebe",
        "WEB_GRAY" | "WEB_GREY" => "#808080",
        "DARK_GRAY" | "DARK_GREY" => "#a9a9a9",
        "LIGHT_GRAY" | "LIGHT_GREY" => "#d3d3d3",
        "DIM_GRAY" | "DIM_GREY" => "#696969",
        "SLATE_GRAY" | "SLATE_GREY" => "#708090",
        "ORANGE" => "#ffa500",
        "DARK_ORANGE" => "#ff8c00",
        "ORANGE_RED" => "#ff4500",
        "TOMATO" => "#ff6347",
        "CORAL" => "#ff7f50",
        "CRIMSON" => "#dc143c",
        "PURPLE" => "#a020f0",
        "WEB_PURPLE" => "#800080",
        "INDIGO" => "#4b0082",
        "VIOLET" => "#ee82ee",
        "DARK_VIOLET" => "#9400d3",
        "PINK" => "#ffc0cb",
        "HOT_PINK" => "#ff69b4",
        "DEEP_PINK" => "#ff1493",
        "GOLD" => "#ffd700",
        "SILVER" => "#c0c0c0",
        "NAVY_BLUE" => "#000080",
        "MIDNIGHT_BLUE" => "#191970",
        "ROYAL_BLUE" => "#4169e1",
        "CORNFLOWER_BLUE" => "#6495ed",
        "DODGER_BLUE" => "#1e90ff",
        "DEEP_SKY_BLUE" => "#00bfff",
        "SKY_BLUE" => "#87ceeb",
        "STEEL_BLUE" => "#4682b4",
        "LIGHT_BLUE" => "#add8e6",
        "DARK_BLUE" => "#00008b",
        "TEAL" => "#008080",
        "TURQUOISE" => "#40e0d0",
        "AQUAMARINE" => "#7fffd4",
        "SPRING_GREEN" => "#00ff7f",
        "SEA_GREEN" => "#2e8b57",
        "FOREST_GREEN" => "#228b22",
        "LIME" => "#00ff00",
        "LIME_GREEN" => "#32cd32",
        "WEB_GREEN" => "#008000",
        "DARK_GREEN" => "#006400",
        "LIGHT_GREEN" => "#90ee90",
        "DARK_RED" => "#8b0000",
        "DARK_CYAN" => "#008b8b",
        "DARK_MAGENTA" => "#8b008b",
        "LIGHT_CORAL" => "#f08080",
        "LIGHT_YELLOW" => "#ffffe0",
        "LIGHT_CYAN" => "#e0ffff",
        "LIGHT_PINK" => "#ffb6c1",
        "BEIGE" => "#f5f5dc",
        "BROWN" => "#a52a2a",
        "MAROON" => "#b03060",
        "WEB_MAROON" => "#800000",
        "OLIVE" => "#808000",
        "WHEAT" => "#f5deb3",
        "WHITE_SMOKE" => "#f5f5f5",
        "ALICE_BLUE" => "#f0f8ff",
        "ANTIQUE_WHITE" => "#faebd7",
        "AZURE" => "#f0ffff",
        "IVORY" => "#fffff0",
        "KHAKI" => "#f0e68c",
        "LAVENDER" => "#e6e6fa",
        "MINT_CREAM" => "#f5fffa",
        "MISTY_ROSE" => "#ffe4e1",
        "ORCHID" => "#da70d6",
        "PLUM" => "#dda0dd",
        "SALMON" => "#fa8072",
        "SIENNA" => "#a0522d",
        "SNOW" => "#fffafa",
        "TAN" => "#d2b48c",
        "THISTLE" => "#d8bfd8",
        _ => return None,
    };
    parse_hex_color(hex)
}

pub fn parse_scene_color(raw: &str) -> Option<Rgba> {
    let trimmed = raw.trim();
    if let Some(inner) = trimmed
        .strip_prefix("Color(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let inner = inner.trim();
        if let Some(hex) = inner
            .strip_prefix('"')
            .and_then(|rest| rest.strip_suffix('"'))
            .or_else(|| {
                inner
                    .strip_prefix('\'')
                    .and_then(|rest| rest.strip_suffix('\''))
            })
        {
            return parse_hex_color(hex).or_else(|| named_godot_color(&hex.to_ascii_uppercase()));
        }
        let nums: Option<Vec<f64>> = inner
            .split(',')
            .map(|part| part.trim().parse::<f64>().ok().filter(|v| v.is_finite()))
            .collect();
        let nums = nums?;
        return match nums.as_slice() {
            [r, g, b] => Some(Rgba::new(*r, *g, *b, 1.0).clamped()),
            [r, g, b, a] => Some(Rgba::new(*r, *g, *b, *a).clamped()),
            _ => None,
        };
    }
    if let Some(inner) = trimmed
        .strip_prefix("Color8(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let nums: Option<Vec<f64>> = inner
            .split(',')
            .map(|part| part.trim().parse::<f64>().ok().filter(|v| v.is_finite()))
            .collect();
        let nums = nums?;
        return match nums.as_slice() {
            [r, g, b] => Some(Rgba::new(*r / 255.0, *g / 255.0, *b / 255.0, 1.0).clamped()),
            [r, g, b, a] => {
                Some(Rgba::new(*r / 255.0, *g / 255.0, *b / 255.0, *a / 255.0).clamped())
            }
            _ => None,
        };
    }
    None
}

pub(crate) fn matches_base_or_shade(
    rgba: Rgba,
    oklch: Oklch,
    policy: &ResolvedButtonOklch,
) -> bool {
    let deltas: Vec<f64> = if policy.shade_lightness_deltas.is_empty() {
        vec![0.0]
    } else {
        policy.shade_lightness_deltas.clone()
    };
    for hex in &policy.base_colors {
        let Some(base_rgba) = parse_hex_color(hex) else {
            continue;
        };
        if colors_match(rgba, base_rgba) {
            return true;
        }
        let base_oklch = base_rgba.to_oklch();
        if oklch.c <= policy.neutral_max_chroma || base_oklch.c <= policy.neutral_max_chroma {
            continue;
        }
        if hue_distance_deg(oklch.h, base_oklch.h) > policy.hue_group_tolerance_deg {
            continue;
        }
        let l_ok = deltas.iter().any(|delta| {
            (oklch.l - (base_oklch.l + *delta)).abs() <= policy.lightness_tolerance + 1e-4
        });
        if l_ok {
            return true;
        }
    }
    false
}

pub(crate) fn check_button_palette_cardinality(
    mut fills: Vec<RecordedButtonFill>,
    policy: &ResolvedButtonOklch,
    diagnostics: &mut Vec<Diagnostic>,
) {
    fills.sort_by(|left, right| {
        (&left.path, left.line, left.column, left.rgba.to_hex()).cmp(&(
            &right.path,
            right.line,
            right.column,
            right.rgba.to_hex(),
        ))
    });
    struct HueGroup {
        rep_h: f64,
        shades: Vec<(f64, RecordedButtonFill)>,
    }
    let mut groups: Vec<HueGroup> = Vec::new();
    for fill in fills {
        if fill.oklch.c <= policy.neutral_max_chroma || fill.rgba.a <= 1e-4 {
            continue;
        }
        if let Some(group) = groups
            .iter_mut()
            .find(|g| hue_distance_deg(g.rep_h, fill.oklch.h) <= policy.hue_group_tolerance_deg)
        {
            if !group
                .shades
                .iter()
                .any(|(l, _)| (fill.oklch.l - *l).abs() <= 0.015)
            {
                group.shades.push((fill.oklch.l, fill));
            }
        } else {
            let rep_h = fill.oklch.h;
            groups.push(HueGroup {
                rep_h,
                shades: vec![(fill.oklch.l, fill)],
            });
        }
    }
    if groups.len() > policy.max_base_colors {
        let total = groups.len();
        for group in &groups[policy.max_base_colors..] {
            if let Some((_, first)) = group.shades.first() {
                diagnostics.push(issue(
                    &first.path,
                    first.line,
                    first.column,
                    BUTTON_COLOR,
                    &first.item,
                    &format!(
                        "{} (OKLCH L={:.2} C={:.3} H={:.0}°, {} distinct button base hues)",
                        first.rgba.to_hex(),
                        first.oklch.l,
                        first.oklch.c,
                        first.oklch.h,
                        total
                    ),
                    &format!(
                        "at most {} distinct button base hue families",
                        policy.max_base_colors
                    ),
                ));
            }
        }
    }
    for group in &groups {
        if group.shades.len() <= policy.max_shades_per_color {
            continue;
        }
        let count = group.shades.len();
        for (_, excess) in &group.shades[policy.max_shades_per_color..] {
            diagnostics.push(issue(
                &excess.path,
                excess.line,
                excess.column,
                BUTTON_COLOR,
                &excess.item,
                &format!(
                    "{} (OKLCH L={:.2} C={:.3} H={:.0}°, {} shades in hue family)",
                    excess.rgba.to_hex(),
                    excess.oklch.l,
                    excess.oklch.c,
                    excess.oklch.h,
                    count
                ),
                &format!(
                    "at most {} shades per button base color",
                    policy.max_shades_per_color
                ),
            ));
        }
    }
}
