//! WeChat-style palettes (light / dark) and small colour helpers.

use rune::Color;

/// sRGB bytes to Rune's linear [`Color`] with straight `a` alpha (also used for `srgb(r,g,b,1.0)`).
pub fn mix(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color::srgb_u8(r, g, b).alpha(a)
}

/// Parse `#RRGGBB` or `#RRGGBBAA` (sRGB) into a linear [`Color`].
pub fn hx(s: &str) -> Color {
    let s = s.trim_start_matches('#');
    let b = |i: usize| u8::from_str_radix(s.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
    let a = if s.len() >= 8 { b(6) as f32 / 255.0 } else { 1.0 };
    mix(b(0), b(2), b(4), a)
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    /// Page / list background (WeChat light: #EDEDED, dark: #111111).
    pub list_bg: Color,
    /// Cell background of white cards (light: #FFFFFF, dark: #191919).
    pub cell_bg: Color,
    pub cell_press: Color,
    pub bar_bg: Color,
    pub chat_bg: Color,
    pub composer_bg: Color,
    pub panel_bg: Color,
    pub input_bg: Color,
    pub border: Color,
    pub divider: Color,
    pub text: Color,
    pub text_dim: Color,
    pub text_muted: Color,
    pub link: Color,
    pub accent: Color,
    pub accent_press: Color,
    pub on_accent: Color,
    pub bubble_in: Color,
    pub bubble_in_text: Color,
    pub bubble_out: Color,
    pub bubble_out_text: Color,
    pub hover: Color,
    pub active: Color,
    pub card: Color,
    pub danger: Color,
    pub badge: Color,
    pub pinned_bg: Color,
    pub tab_bg: Color,
    pub tab_inactive: Color,
    pub system_bg: Color,
    pub system_text: Color,
    pub switch_off: Color,
    pub menu_bg: Color,
    pub menu_text: Color,
    pub menu_divider: Color,
    pub scrim: Color,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                dark,
                list_bg: hx("#111111"),
                cell_bg: hx("#191919"),
                cell_press: hx("#232323"),
                bar_bg: hx("#1E1E1E"),
                chat_bg: hx("#111111"),
                composer_bg: hx("#1E1E1E"),
                panel_bg: hx("#1E1E1E"),
                input_bg: hx("#2C2C2C"),
                border: hx("#2E2E2E"),
                divider: hx("#2A2A2A"),
                text: hx("#D5D5D5"),
                text_dim: hx("#8E8E8E"),
                text_muted: hx("#5E5E5E"),
                link: hx("#7D90A9"),
                accent: hx("#07C160"),
                accent_press: hx("#06AD56"),
                on_accent: hx("#FFFFFF"),
                bubble_in: hx("#2C2C2C"),
                bubble_in_text: hx("#D5D5D5"),
                bubble_out: hx("#3EB575"),
                bubble_out_text: hx("#FFFFFF"),
                hover: hx("#232323"),
                active: hx("#2A2A2A"),
                card: hx("#191919"),
                danger: hx("#FA5151"),
                badge: hx("#FA5151"),
                pinned_bg: hx("#191919"),
                tab_bg: hx("#191919"),
                tab_inactive: hx("#7F7F7F"),
                system_bg: hx("#2C2C2C"),
                system_text: hx("#8E8E8E"),
                switch_off: hx("#3A3A3A"),
                menu_bg: hx("#2C2C2C"),
                menu_text: hx("#E5E5E5"),
                menu_divider: hx("#3A3A3A"),
                scrim: mix(0, 0, 0, 0.55),
            }
        } else {
            Self {
                dark,
                list_bg: hx("#EDEDED"),
                cell_bg: hx("#FFFFFF"),
                cell_press: hx("#E5E5E5"),
                bar_bg: hx("#EDEDED"),
                chat_bg: hx("#EDEDED"),
                composer_bg: hx("#F7F7F7"),
                panel_bg: hx("#F7F7F7"),
                input_bg: hx("#FFFFFF"),
                border: hx("#DCDCDC"),
                divider: hx("#E5E5E5"),
                text: hx("#191919"),
                text_dim: hx("#999999"),
                text_muted: hx("#B2B2B2"),
                link: hx("#576B95"),
                accent: hx("#07C160"),
                accent_press: hx("#06AD56"),
                on_accent: hx("#FFFFFF"),
                bubble_in: hx("#FFFFFF"),
                bubble_in_text: hx("#191919"),
                bubble_out: hx("#95EC69"),
                bubble_out_text: hx("#191919"),
                hover: hx("#E5E5E5"),
                active: hx("#D9D9D9"),
                card: hx("#FFFFFF"),
                danger: hx("#FA5151"),
                badge: hx("#FA5151"),
                pinned_bg: hx("#F7F7F7"),
                tab_bg: hx("#F7F7F7"),
                tab_inactive: hx("#7F7F7F"),
                system_bg: hx("#DADADA"),
                system_text: hx("#FFFFFF"),
                switch_off: hx("#E5E5E5"),
                menu_bg: hx("#4C4C4C"),
                menu_text: hx("#FFFFFF"),
                menu_divider: mix(255, 255, 255, 0.12),
                scrim: mix(0, 0, 0, 0.42),
            }
        }
    }
}

/// Deterministic gradient pair for a name-based avatar.
pub fn avatar_colors(id: &str) -> (Color, Color) {
    const PAIRS: [(&str, &str); 10] = [
        ("#5B8DEF", "#3E6BD6"),
        ("#F2994A", "#E07B2E"),
        ("#27AE60", "#1E8E4E"),
        ("#9B51E0", "#7B3BC4"),
        ("#EB5757", "#D14343"),
        ("#2D9CDB", "#1F7FB8"),
        ("#F2C94C", "#D9A92E"),
        ("#56CCF2", "#3AA8D0"),
        ("#BB6BD9", "#9A4BB8"),
        ("#6FCF97", "#4DAE76"),
    ];
    let h = id.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) as usize;
    let (a, b) = PAIRS[h % PAIRS.len()];
    (hx(a), hx(b))
}

/// First glyph shown on a gradient avatar.
pub fn initial(name: &str) -> String {
    match name.chars().next() {
        Some(c) => c.to_uppercase().collect(),
        None => "?".to_string(),
    }
}
