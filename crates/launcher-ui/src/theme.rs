use std::borrow::Cow;

use gpui::{App, FontWeight, Pixels, Rgba, px, rgb};

pub const FONT_FAMILY: &str = "Barlow";

pub const BG: u32 = 0x0d0b1e;
pub const BAR: u32 = 0x09081a;
pub const SURFACE: u32 = 0x15132c;
pub const SURFACE_HOVER: u32 = 0x1e1b3b;
pub const SURFACE_RAISED: u32 = 0x221f44;
pub const SURFACE_RAISED_HOVER: u32 = 0x2c2856;
pub const BORDER: u32 = 0x262248;
pub const BORDER_STRONG: u32 = 0x37325f;

pub const ACCENT: u32 = 0xff5c7a;
pub const ACCENT_HOVER: u32 = 0xff7891;
pub const ACCENT_PRESSED: u32 = 0xe0405f;
pub const ACCENT_SOFT: u32 = 0x3a1a37;

pub const SUCCESS: u32 = 0x4ade80;

pub const TEXT: u32 = 0xffffff;
pub const TEXT_MUTED: u32 = 0xa9a5cc;
pub const TEXT_DIM: u32 = 0x6c6893;
pub const TEXT_ON_ACCENT: u32 = 0x1a0b16;

pub const DISPLAY_WEIGHT: FontWeight = FontWeight::BLACK;

pub const SLANT: f32 = 0.22;
pub const SLANT_MAX: Pixels = px(14.0);
pub const SLANT_RADIUS: f32 = 7.0;

pub const RADIUS: Pixels = px(6.0);
pub const RADIUS_LG: Pixels = px(10.0);

pub const TOP_BAR_HEIGHT: Pixels = px(68.0);
pub const BOTTOM_BAR_HEIGHT: Pixels = px(84.0);
pub const SIDE_PANEL_WIDTH: Pixels = px(270.0);
pub const CARD_WIDTH: Pixels = px(312.0);
pub const CARD_HEIGHT: Pixels = px(70.0);

pub fn color(hex: u32) -> Rgba {
    rgb(hex)
}

pub fn load_fonts(cx: &App) {
    let fonts: Vec<Cow<'static, [u8]>> = vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/Barlow-Regular.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/Barlow-Medium.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/Barlow-SemiBold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/Barlow-Bold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/Barlow-ExtraBoldItalic.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/Barlow-BlackItalic.ttf").as_slice()),
    ];
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        log::error!("não deu pra carregar as fontes: {error:#}");
    }
}
