//! Discord's dark and light palettes and small colour helpers.

use rune::Color;

pub fn hx(s: &str) -> Color {
    if s.starts_with('#') {
        rune::hex(s).unwrap_or(Color::WHITE)
    } else {
        rune::hex(&format!("#{s}")).unwrap_or(Color::WHITE)
    }
}

pub fn mix_alpha(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color::srgb_u8(r, g, b).alpha(a)
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg_rail: Color,
    pub bg_sidebar: Color,
    pub bg_chat: Color,
    pub bg_composer: Color,
    pub bg_input: Color,
    pub bg_floating: Color,
    pub bg_modal: Color,
    pub bg_card: Color,
    pub bg_user: Color,
    pub bg_hover: Color,
    pub bg_active: Color,
    pub bg_code: Color,
    pub bg_embed: Color,
    pub border: Color,
    pub divider: Color,
    pub scrim: Color,
    pub text: Color,
    pub text_muted: Color,
    pub text_dim: Color,
    pub header_muted: Color,
    pub blurp: Color,
    pub blurp_hover: Color,
    pub blurp_soft: Color,
    pub mention_text: Color,
    pub mention_bg: Color,
    pub green: Color,
    pub green_hover: Color,
    pub yellow: Color,
    pub yellow_bg: Color,
    pub red: Color,
    pub link: Color,
    pub pill_on_dark: Color,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                dark: true,
                bg_rail: hx("#1E1F22"),
                bg_sidebar: hx("#2B2D31"),
                bg_chat: hx("#313338"),
                bg_composer: hx("#383A40"),
                bg_input: hx("#1E1F22"),
                bg_floating: hx("#111214"),
                bg_modal: hx("#313338"),
                bg_card: hx("#232428"),
                bg_user: hx("#232428"),
                bg_hover: hx("#35363C"),
                bg_active: hx("#404249"),
                bg_code: hx("#2B2D31"),
                bg_embed: hx("#2B2D31"),
                border: hx("#232428"),
                divider: mix_alpha(78, 80, 88, 0.48),
                scrim: mix_alpha(0, 0, 0, 0.62),
                text: hx("#F2F3F5"),
                text_muted: hx("#B5BAC1"),
                text_dim: hx("#949BA4"),
                header_muted: hx("#B5BAC1"),
                blurp: hx("#5865F2"),
                blurp_hover: hx("#4752C4"),
                blurp_soft: mix_alpha(88, 101, 242, 0.18),
                mention_text: hx("#C9CDFF"),
                mention_bg: mix_alpha(88, 101, 242, 0.28),
                green: hx("#23A559"),
                green_hover: hx("#1A8044"),
                yellow: hx("#F0B232"),
                yellow_bg: mix_alpha(240, 178, 50, 0.10),
                red: hx("#F23F43"),
                link: hx("#00A8FC"),
                pill_on_dark: hx("#F2F3F5"),
            }
        } else {
            Self {
                dark: false,
                bg_rail: hx("#E3E5E8"),
                bg_sidebar: hx("#F2F3F5"),
                bg_chat: hx("#FFFFFF"),
                bg_composer: hx("#EBEDEF"),
                bg_input: hx("#E3E5E8"),
                bg_floating: hx("#FFFFFF"),
                bg_modal: hx("#FFFFFF"),
                bg_card: hx("#F2F3F5"),
                bg_user: hx("#EBEDEF"),
                bg_hover: hx("#E9EAED"),
                bg_active: hx("#D8DCE2"),
                bg_code: hx("#F2F3F5"),
                bg_embed: hx("#F2F3F5"),
                border: hx("#E3E5E8"),
                divider: hx("#E3E5E8"),
                scrim: mix_alpha(0, 0, 0, 0.45),
                text: hx("#232428"),
                text_muted: hx("#4E5058"),
                text_dim: hx("#6D6F78"),
                header_muted: hx("#4E5058"),
                blurp: hx("#5865F2"),
                blurp_hover: hx("#4752C4"),
                blurp_soft: mix_alpha(88, 101, 242, 0.12),
                mention_text: hx("#3B45B8"),
                mention_bg: mix_alpha(88, 101, 242, 0.16),
                green: hx("#23A559"),
                green_hover: hx("#1A8044"),
                yellow: hx("#C9850A"),
                yellow_bg: mix_alpha(240, 178, 50, 0.14),
                red: hx("#DA373C"),
                link: hx("#006CE7"),
                pill_on_dark: hx("#FFFFFF"),
            }
        }
    }
}
