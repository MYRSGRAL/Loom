use super::{Rgba, Theme};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassStyle {
    pub dark: bool,
    pub radius: Option<f64>,
    pub tint: Option<Rgba>,
    pub strength: f64,
    pub border: bool,
    pub shadow: bool,
    pub force_blur: bool,
    pub custom_tint: bool,
    pub clip: bool,
    pub clear: bool,
}

pub fn glass_fill(theme: &Theme, dark: bool, shown: Option<Rgba>, alpha: f64, reduce_transparency: bool) -> Rgba {
    let color = shown.unwrap_or_else(|| theme.token("card"));
    let share = shown.map_or(alpha, |t| t[3]);
    let base = if dark { [0.17, 0.17, 0.18] } else { [1.; 3] };
    let mut fill = [0.; 4];
    for i in 0..3 {
        fill[i] = base[i] * (1. - share) + color[i] * share;
    }
    fill[3] = if reduce_transparency {
        1.
    } else if dark {
        0.94
    } else {
        0.97
    };
    fill
}
