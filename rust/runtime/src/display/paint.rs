use super::theme::{Ink, Theme};
use crate::layout::style::{Align, Input};

const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub offset: [f64; 2],
    pub scale: [f64; 3],
    pub rotation: f64,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            offset: [0.0; 2],
            scale: [1.0; 3],
            rotation: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub radius: f64,
    pub border: f64,
    pub opacity: f64,
    pub depth: f64,
    pub background: Ink,
    pub foreground: Ink,
    pub tint: Ink,
    pub border_ink: Ink,
    pub vector: u32,
    pub align: Align,
    pub clips: bool,
    pub corners: bool,
}

impl Default for Paint {
    fn default() -> Self {
        Self {
            radius: 0.0,
            border: 0.0,
            opacity: 1.0,
            depth: 0.0,
            background: Ink::NONE,
            foreground: Ink::NONE,
            tint: Ink::NONE,
            border_ink: Ink::NONE,
            vector: NONE,
            align: Align::Start,
            clips: false,
            corners: false,
        }
    }
}

pub(crate) mod key {
    pub const BACKGROUND: u16 = 17;
    pub const FOREGROUND: u16 = 18;
    pub const CORNER_RADIUS: u16 = 19;
    pub const BORDER_COLOR: u16 = 20;
    pub const BORDER_WIDTH: u16 = 21;
    pub const OPACITY: u16 = 22;
    pub const TEXT_ALIGN: u16 = 28;
    pub const CLIP: u16 = 42;
    pub const OFFSET_X: u16 = 44;
    pub const OFFSET_Y: u16 = 45;
    pub const SCALE: u16 = 46;
    pub const ROTATION: u16 = 47;
    pub const TINT: u16 = 50;
    pub const CORNERS: u16 = 109;
    pub const SVG: u16 = 112;
    pub const SCALE_X: u16 = 146;
    pub const SCALE_Y: u16 = 147;
    pub const Z_INDEX: u16 = 174;
}

fn or(value: f64, default: f64) -> f64 {
    if value.is_nan() { default } else { value }
}

fn ink(theme: &mut Theme, value: Input<'_>, clears: bool) -> Ink {
    value.text().map_or(Ink::NONE, |name| theme.ink(name, clears))
}

impl Paint {
    pub(crate) fn apply(&mut self, theme: &mut Theme, key: u16, value: Input<'_>) {
        match key {
            key::BACKGROUND => self.background = ink(theme, value, false),
            key::FOREGROUND => self.foreground = ink(theme, value, true),
            key::TINT => self.tint = ink(theme, value, false),
            key::BORDER_COLOR => self.border_ink = ink(theme, value, true),
            key::CORNER_RADIUS => self.radius = or(value.finite(), 0.0),
            key::BORDER_WIDTH => self.border = or(value.finite(), 0.0),
            key::OPACITY => self.opacity = or(value.finite(), 1.0),
            key::Z_INDEX => self.depth = or(value.double().unwrap_or(0.0), -1000.0).clamp(-1000.0, 1000.0),
            key::TEXT_ALIGN => {
                self.align = match value.text().unwrap_or("") {
                    "center" | "middle" => Align::Center,
                    "trailing" | "bottom" | "end" => Align::End,
                    "stretch" | "fill" => Align::Stretch,
                    _ => Align::Start,
                }
            }
            key::CLIP => self.clips = value.truthy(),
            key::CORNERS => self.corners = !matches!(value, Input::Null),
            key::SVG => {
                let index = value.int().and_then(|i| u32::try_from(i).ok());
                self.vector = index.unwrap_or(NONE);
            }
            _ => {}
        }
    }
}

impl Pose {
    pub(crate) fn apply(&mut self, key: u16, value: Input<'_>) {
        let number = value.finite();
        match key {
            key::OFFSET_X => self.offset[0] = or(number, 0.0),
            key::OFFSET_Y => self.offset[1] = or(number, 0.0),
            key::SCALE => self.scale[0] = or(number, 1.0),
            key::SCALE_X => self.scale[1] = or(number, 1.0),
            key::SCALE_Y => self.scale[2] = or(number, 1.0),
            key::ROTATION => self.rotation = or(number, 0.0),
            _ => {}
        }
    }

    pub(crate) fn has(key: u16) -> bool {
        matches!(key, key::OFFSET_X..=key::ROTATION | key::SCALE_X | key::SCALE_Y)
    }
}
