use crate::number::{max, min};
use crate::{Point, Preset, Size, Timing};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DirectionalSlide {
    direction: Point,
    pub fades: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SlidePace {
    Timed(Timing),
    GentleSpring,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlideMotion {
    pub offset: Point,
    pub duration: f64,
    pub pace: SlidePace,
    pub fade: Option<Timing>,
}

impl DirectionalSlide {
    pub fn named(name: &str) -> Option<Self> {
        let base = name.strip_suffix("Fade");
        let (x, y) = match base.unwrap_or(name) {
            "slideRight" => (1., 0.),
            "slideLeft" => (-1., 0.),
            "slideBottom" => (0., 1.),
            "slideTop" => (0., -1.),
            _ => return None,
        };
        Some(Self { direction: Point { x, y }, fades: base.is_some() })
    }

    pub fn offset(self, distance: Option<f64>, size: Size, flipped: bool) -> Point {
        let along = if self.direction.x != 0. { size.width } else { size.height };
        let length = min(100_000., max(0., distance.unwrap_or(along)));
        Point { x: self.direction.x * length, y: self.direction.y * length * if flipped { 1. } else { -1. } }
    }

    pub fn motion(
        self,
        distance: Option<f64>,
        size: Size,
        flipped: bool,
        duration: f64,
        timing: Timing,
        spring: bool,
    ) -> SlideMotion {
        SlideMotion {
            offset: self.offset(distance, size, flipped),
            duration,
            pace: if spring { SlidePace::GentleSpring } else { SlidePace::Timed(timing) },
            fade: self.fades.then_some(if spring { Timing::Preset(Preset::EaseOut) } else { timing }),
        }
    }
}
