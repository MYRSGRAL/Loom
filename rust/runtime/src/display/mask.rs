use super::effects::{Cap, Join, MaskKind};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum MaskOperand {
    Shape(MaskKind),
    Path {
        data: Arc<str>,
        outline: Vec<f64>,
        stroke: f64,
        cap: Cap,
        join: Join,
        even_odd: bool,
    },
    Image {
        name: Arc<str>,
        slice: Option<Arc<str>>,
        asset_scale: Option<f64>,
        fallback: Option<MaskKind>,
    },
    Sweep {
        thinking: bool,
        band: Option<f64>,
        alpha: f64,
        period: f64,
    },
    Shimmer,
}

impl MaskOperand {
    pub fn kind(&self) -> MaskKind {
        match self {
            Self::Shape(kind) => *kind,
            Self::Path { .. } => MaskKind::Path,
            Self::Image { .. } => MaskKind::Image,
            Self::Sweep { .. } => MaskKind::Sweep,
            Self::Shimmer => MaskKind::Shimmer,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaskBand {
    pub center: f64,
    pub reach: f64,
    pub middle: f64,
    pub rest: f64,
}
impl MaskBand {
    pub fn alpha(self, x: f64) -> f64 {
        if self.reach > 0.0 {
            self.middle + (self.rest - self.middle) * ((x - self.center).abs() / self.reach).min(1.0)
        } else {
            self.rest
        }
    }
}
impl MaskOperand {
    pub fn at(&self, width: f64, time: f64) -> Option<MaskBand> {
        use loom_motion::{Preset, TimingCurve};
        let phase = |period, curve: Preset| {
            let t = time % period;
            let t = if t < 0.0 { t + period } else { t };
            TimingCurve::new(curve.control_points()).value(t / period)
        };
        match self {
            Self::Sweep {
                thinking,
                band,
                alpha,
                period,
            } => {
                let band = band.unwrap_or(if *thinking { width.max(80.) } else { 80. }).max(1.);
                let progress = phase(*period, if *thinking { Preset::EaseInOut } else { Preset::EaseOut });
                Some(MaskBand {
                    center: (width + band) * progress - band / 2.,
                    reach: band / 2.,
                    middle: *alpha,
                    rest: 1.,
                })
            }
            Self::Shimmer => {
                let t = phase(1.6, Preset::EaseInOut);
                let center = width * (-0.3 + (1.3 - (-0.3)) * t);
                Some(MaskBand {
                    center,
                    reach: width * 1.6 * t - center,
                    middle: 1.,
                    rest: 0.35,
                })
            }
            _ => None,
        }
    }
}
