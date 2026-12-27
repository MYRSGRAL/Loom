use crate::{
    TableRange,
    list::{BoxShape, Glass, Quad, Shadow},
    runtime::{Rgba, Theme, packed},
};

#[derive(Clone, Copy, Debug, Default)]
pub enum Appearance {
    #[default]
    System,
    Dark,
    Light,
    Chrome,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Panel {
    pub appearance: Appearance,
    pub radius: Option<f64>,
    pub tint: Option<Rgba>,
    pub tint_alpha: Option<f64>,
    pub custom_tint: bool,
    pub force_blur: bool,
    pub border: Option<bool>,
    pub shadow: Option<bool>,
    pub reduce_transparency: bool,
    pub clear: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Frost {
    pub blur: f64,
    pub saturation: f64,
    pub brightness: f64,
    pub tone: u32,
    pub tint: u32,
}

impl Frost {
    pub fn valid(self) -> bool {
        (0.0..=400.).contains(&self.blur)
            && (self.saturation as f32).is_finite()
            && (self.brightness as f32).is_finite()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PanelLook {
    pub dark: bool,
    pub fill: Rgba,
    pub lens_tint: Option<Rgba>,
    pub frost: Frost,
    pub glass: Glass,
}

fn channel(value: f64) -> f64 {
    if value.is_nan() {
        0.
    } else {
        value.clamp(0., 1.)
    }
}

impl Panel {
    pub fn resolve(
        self,
        theme: &Theme,
        mut shape: BoxShape,
        base_tint: Option<Rgba>,
        program: TableRange,
    ) -> PanelLook {
        let dark = match self.appearance {
            Appearance::System => theme.dark,
            Appearance::Light => false,
            Appearance::Dark => true,
            Appearance::Chrome => {
                let [r, g, b, _] = theme.token("background");
                0.2126 * r + 0.7152 * g + 0.0722 * b < 0.5
            }
        };
        let radius = self.radius.filter(|v| !v.is_nan());
        if radius.is_some() || shape.radii == [0.; 4] {
            let limit = shape.frame.width.min(shape.frame.height).max(0.) / 2.;
            shape.radii = [radius.unwrap_or(16.).clamp(0., limit) as f32; 4];
            shape.smooth = false;
        }
        let strength = self.tint_alpha.filter(|v| !v.is_nan()).map(channel);
        let own = self.tint.map(|rgba| {
            let mut tint = rgba.map(channel);
            if !self.custom_tint
                && let Some(alpha) = strength
            {
                tint[3] = alpha;
            }
            tint
        });
        let alpha = strength.unwrap_or(0.3);
        let shown = own.or_else(|| base_tint.map(|[r, g, b, _]| [r, g, b, alpha]));
        let lens_tint = if self.clear { own } else { shown };
        let fill = loom_runtime::display::glass_fill(theme, dark, shown, alpha, self.reduce_transparency);
        let tint = if self.force_blur {
            own.filter(|_| self.custom_tint)
        } else {
            shown
        }
        .unwrap_or([0.; 4]);
        let frost = if self.force_blur {
            Frost {
                blur: 30.,
                saturation: if dark { 0.87 } else { 0.19 },
                brightness: 0.,
                tone: packed(
                    if dark {
                        [0.23, 0.23, 0.23, 0.46]
                    } else {
                        [0.98, 0.98, 0.98, 0.795]
                    },
                    1.,
                ),
                tint: packed(tint, 1.),
            }
        } else {
            Frost {
                blur: 5.5,
                saturation: if dark { 1.12 } else { 1.19 },
                brightness: if dark { 0. } else { 0.055 },
                tone: if dark {
                    0x60606066
                } else {
                    packed([1., 1., 1., 0.365], 1.)
                },
                tint: packed(tint, 1.),
            }
        };
        let opaque = self.force_blur && tint[3] >= 1.;
        let border = self.border.unwrap_or(true);
        let panel = Quad {
            shape,
            color: if opaque { frost.tint } else { packed(fill, 1.) },
            border: if border { 0.5 } else { 0. },
            border_color: if !border {
                0
            } else if dark {
                packed([1., 1., 1., 0.12], 1.)
            } else {
                packed([0., 0., 0., 0.06], 1.)
            },
            gradient: None,
        };
        let glass = Glass {
            panel,
            program: if self.force_blur || self.reduce_transparency {
                TableRange::default()
            } else {
                program
            },
            shadow: self.shadow.unwrap_or(true),
            frost: (!opaque && !self.reduce_transparency).then_some(frost),
        };
        PanelLook {
            dark,
            fill,
            lens_tint,
            frost,
            glass,
        }
    }
}

impl Glass {
    pub fn shadow(self) -> Option<Shadow> {
        self.shadow.then_some(Shadow {
            shape: self.panel.shape,
            offset: [0., 1.],
            blur: 6.,
            spread: 0.,
            inset: false,
            color: packed([0., 0., 0., 0.12], 1.),
        })
    }
}
