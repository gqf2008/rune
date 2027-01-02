//! Feishu-style palettes (light / dark) and small colour helpers.

use rune::Color;

/// sRGB bytes to Rune's linear [`Color`] with straight `a` alpha.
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
    /// Page / list background (Feishu light: #F5F6F7, dark: #121212).
    pub list_bg: Color,
    /// Cell background of white cards (light: #FFFFFF, dark: #1F1F1F).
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
                list_bg: hx("#121212"),
                cell_bg: hx("#1F1F1F"),
                cell_press: hx("#2A2A2A"),
                bar_bg: hx("#1A1A1A"),
                chat_bg: hx("#121212"),
                composer_bg: hx("#1A1A1A"),
                panel_bg: hx("#1A1A1A"),
                input_bg: hx("#2B2B2D"),
                border: hx("#2E2E30"),
                divider: hx("#2A2A2C"),
                text: hx("#E8E9EB"),
                text_dim: hx("#9A9DA3"),
                text_muted: hx("#6B6F76"),
                link: hx("#7BA2FF"),
                accent: hx("#4C88FF"),
                accent_press: hx("#3370FF"),
                on_accent: hx("#FFFFFF"),
                bubble_in: hx("#2B2B2D"),
                bubble_in_text: hx("#E8E9EB"),
                bubble_out: hx("#3370FF"),
                bubble_out_text: hx("#FFFFFF"),
                hover: hx("#262628"),
                active: hx("#303033"),
                card: hx("#1F1F1F"),
                danger: hx("#F76965"),
                badge: hx("#F54A45"),
                pinned_bg: hx("#1B1B1C"),
                tab_bg: hx("#1A1A1A"),
                tab_inactive: hx("#7A7E85"),
                system_bg: hx("#2B2B2D"),
                system_text: hx("#9A9DA3"),
                switch_off: hx("#3A3A3D"),
                menu_bg: hx("#2B2B2D"),
                menu_text: hx("#E8E9EB"),
                menu_divider: hx("#3A3A3D"),
                scrim: mix(0, 0, 0, 0.55),
            }
        } else {
            Self {
                dark,
                list_bg: hx("#F5F6F7"),
                cell_bg: hx("#FFFFFF"),
                cell_press: hx("#EBECEF"),
                bar_bg: hx("#FFFFFF"),
                chat_bg: hx("#F5F6F7"),
                composer_bg: hx("#FFFFFF"),
                panel_bg: hx("#F7F8FA"),
                input_bg: hx("#F2F3F5"),
                border: hx("#E5E6EB"),
                divider: hx("#F0F1F5"),
                text: hx("#1F2329"),
                text_dim: hx("#646A73"),
                text_muted: hx("#8F959E"),
                link: hx("#3370FF"),
                accent: hx("#3370FF"),
                accent_press: hx("#245BDB"),
                on_accent: hx("#FFFFFF"),
                bubble_in: hx("#FFFFFF"),
                bubble_in_text: hx("#1F2329"),
                bubble_out: hx("#3370FF"),
                bubble_out_text: hx("#FFFFFF"),
                hover: hx("#F2F3F5"),
                active: hx("#E8EAED"),
                card: hx("#FFFFFF"),
                danger: hx("#F54A45"),
                badge: hx("#F54A45"),
                pinned_bg: hx("#F0F1F5"),
                tab_bg: hx("#FFFFFF"),
                tab_inactive: hx("#8F959E"),
                system_bg: hx("#E5E6EB"),
                system_text: hx("#646A73"),
                switch_off: hx("#DEE0E3"),
                menu_bg: hx("#FFFFFF"),
                menu_text: hx("#1F2329"),
                menu_divider: hx("#E5E6EB"),
                scrim: mix(0, 0, 0, 0.42),
            }
        }
    }
}

/// Deterministic gradient pair for a name-based avatar.
pub fn avatar_colors(id: &str) -> (Color, Color) {
    const PAIRS: [(&str, &str); 10] = [
        ("#5B8DEF", "#3370FF"),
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
