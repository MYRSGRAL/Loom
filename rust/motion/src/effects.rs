use crate::number::{max, min};
use crate::transforms::Matrix;
use crate::{Point, Rect, Size};
use std::f64::consts::PI;
pub const CAPTURE_DENSITY: f64 = 1.5;
pub fn mask_height(height: f64) -> f64 {
    max(1., min(2048., height))
}
pub struct BlurLayout {
    pub gradient: Rect,
    pub solid: Rect,
    pub start: Point,
    pub end: Point,
}
pub fn blur(size: Size, height: f64, edge: f64, top: bool) -> BlurLayout {
    let h = min(size.height, max(0., edge * (size.height / max(1., height))));
    let gradient = Rect::new(0., if top { 0. } else { size.height - h }, size.width, h);
    let solid = Rect::new(0., if top { h } else { 0. }, size.width, size.height - h);
    BlurLayout {
        gradient,
        solid,
        start: Point { x: 0., y: if top { gradient.max_y() } else { gradient.min_y() } },
        end: Point { x: 0., y: if top { gradient.min_y() } else { gradient.max_y() } },
    }
}
pub const DEPTH: f64 = 25.;
pub const LEAD: f64 = 4.;
pub const FADE: f64 = 6.;
pub const STRIP_COUNT: usize = 8;
pub const PERSPECTIVE: f64 = 1. / 240.;
pub const MASK_STEPS: usize = 5;
pub const MASK_START: Point = Point { x: 0., y: 1. - FADE / DEPTH };
pub const MASK_END: Point = Point { x: 0., y: 1. };
pub fn mask_stops() -> impl Iterator<Item = (f64, f64)> {
    (0..=MASK_STEPS).map(|i| {
        let v = i as f64 / MASK_STEPS as f64;
        (v, 1. - v * v)
    })
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strip {
    pub bounds: Rect,
    pub position: Point,
    pub transform: Matrix,
    pub portal: Rect,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bend {
    pub viewport: Rect,
    pub clip: Rect,
    pub edge: Rect,
    pub mask: Rect,
    pub length: f64,
    step: f64,
    lead: f64,
    count: usize,
    perspective: f64,
}
impl Bend {
    pub fn standard(size: Size) -> Self {
        Self::new(size, DEPTH, LEAD, STRIP_COUNT, PERSPECTIVE)
    }
    pub fn new(size: Size, depth: f64, lead: f64, count: usize, perspective: f64) -> Self {
        let start = max(0., size.height - depth + lead);
        let viewport = Rect { origin: Point::default(), size };
        let clip = Rect::new(0., 0., size.width, start);
        let edge = Rect::new(0., size.height - depth, size.width, depth);
        let mask = Rect { origin: Point::default(), size: edge.size };
        let step = if count == 0 { 0. } else { PI / 2. / count as f64 };
        let length = if count == 0 { 0. } else { 2. * (step / 2.).sin() * depth };
        Self { viewport, clip, edge, mask, length, step, lead, count, perspective }
    }
    pub fn strips(self) -> impl ExactSizeIterator<Item = Strip> {
        (0..self.count).map(move |i| {
            let angle = i as f64 * self.step;
            let depth = self.edge.size.height;
            let mut m = Matrix::IDENTITY;
            m.0[11] = self.perspective;
            let transform = m
                .translated(0., angle.sin() * depth, (1. - angle.cos()) * depth)
                .rotated(angle + self.step / 2., [1., 0., 0.]);
            let width = self.viewport.size.width;
            Strip {
                bounds: Rect::new(0., 0., width, self.length),
                position: Point { x: width / 2., y: self.lead },
                transform,
                portal: self.viewport.moved(0., -self.clip.size.height - i as f64 * self.length),
            }
        })
    }
}
#[derive(Default)]
pub struct BendStrips {
    size: Size,
}
impl BendStrips {
    pub fn layout(&mut self, size: Size) -> Option<Bend> {
        if self.size == size {
            return None;
        }
        self.size = size;
        Some(Bend::standard(size))
    }
    pub fn remove(disconnect: impl FnMut(usize), detach: impl FnOnce()) {
        (0..STRIP_COUNT).for_each(disconnect);
        detach()
    }
}
pub const FIN_COUNT: i64 = 12;
pub const STEP_INTERVAL: f64 = 0.04;
pub const STEP_ANGLE: f64 = 2. * PI / FIN_COUNT as f64;
pub const STOPPED_ALPHA: f64 = 0.15;
pub fn fin_alpha(position: i64, phase: i64) -> f64 {
    0.85f64.powf(((position as i128 + phase as i128) % FIN_COUNT as i128) as f64)
}
pub fn spinner(size: Size) -> (Point, Point, Point, f64) {
    let l = min(size.width, size.height);
    (
        Point { x: size.width / 2., y: size.height / 2. },
        Point { x: 0., y: 0.234375 * l },
        Point { x: 0., y: 0.421875 * l },
        0.0859375 * l,
    )
}
pub fn checkmark(d: f64) -> (Point, Point, Point, f64) {
    let small = d < 36.;
    let start = Point { x: d / 2. - if small { 7. } else { 10. }, y: d / 2. + 1. };
    let down = if small { 4.5 } else { 7. };
    let corner = Point { x: start.x + down, y: start.y + down };
    let reach = (1. - 0.33) * 1.5;
    let (x, y) = if small { (10., -11.) } else { (15., -16.) };
    (
        start,
        corner,
        Point { x: corner.x + x * reach, y: corner.y + y * reach },
        if (d - 32.).abs() < 0.1 { 2. } else { 2.5 },
    )
}
pub fn play_shape(d: f64) -> (Point, f64) {
    (Point { x: (d - 15.) / 2. + 1.5, y: (d - 18.) / 2. }, if d < 40. { d / 50. } else { 1. })
}
pub fn icon_frame(d: f64, size: Size, offset: Point) -> Rect {
    crate::scale::centered(Size { width: d, height: d }, size).offset(offset.x, offset.y)
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Particle {
    pub position: Point,
    pub velocity: Point,
    pub birth: f64,
    pub lifetime: f64,
}
impl Particle {
    pub fn opacity(self, time: f64) -> f64 {
        let r = max(0., 1. - (time - self.birth) / self.lifetime);
        r * r
    }
}
#[derive(Default)]
pub struct Sparks {
    pub particles: Vec<Particle>,
    previous: Option<f64>,
    remainder: f64,
}
impl Sparks {
    pub fn advance(
        &mut self,
        time: f64,
        head: Point,
        angle: f64,
        mut random: impl FnMut(u32) -> u32,
        mut speed_random: impl FnMut() -> u32,
    ) {
        let elapsed = self.previous.replace(time).map_or(1. / 60., |p| time - p);
        let step = min(1. / 20., max(0., elapsed));
        self.particles.retain_mut(|p| {
            if time - p.birth > p.lifetime {
                return false;
            }
            p.position.x += p.velocity.x * step;
            p.position.y += p.velocity.y * step;
            true
        });
        self.remainder += step * 60.;
        let births = self.remainder as usize;
        self.remainder -= births as f64;
        for _ in 0..births {
            let offset = (random(140) as f64 - 40.) * PI / 180.;
            let direction = angle - PI / 2. + offset;
            let speed = (20. + speed_random() as f64 / u32::MAX as f64 * 4.) * 0.3;
            let lifetime = 0.4 + random(100) as f64 * 0.01;
            let velocity = Point { x: direction.cos() * speed, y: direction.sin() * speed };
            self.particles.push(Particle { position: head, velocity, birth: time, lifetime })
        }
    }
}
pub const GRADIENT_STOPS: [(f64, f64); 90] = [
    (0.0, 1.0),
    (0.020905923344947737, 0.9953703703703703),
    (0.059233449477351915, 0.9907407407407408),
    (0.08710801393728224, 0.9861111111111112),
    (0.10801393728222997, 0.9814814814814814),
    (0.12195121951219512, 0.9768518518518517),
    (0.13240418118466898, 0.9722222222222222),
    (0.14285714285714285, 0.9675925925925926),
    (0.15331010452961671, 0.9629629629629629),
    (0.1602787456445993, 0.9583333333333334),
    (0.17073170731707318, 0.9537037037037037),
    (0.18118466898954705, 0.9490740740740741),
    (0.1916376306620209, 0.9444444444444445),
    (0.20209059233449478, 0.9398148148148149),
    (0.20905923344947736, 0.9351851851851851),
    (0.21254355400696864, 0.9305555555555556),
    (0.21951219512195122, 0.9259259259259259),
    (0.2264808362369338, 0.9212962962962963),
    (0.23344947735191637, 0.9166666666666667),
    (0.23693379790940766, 0.9120370370370371),
    (0.24390243902439024, 0.9074074074074073),
    (0.24738675958188153, 0.9027777777777777),
    (0.25435540069686413, 0.8981481481481481),
    (0.2578397212543554, 0.8935185185185185),
    (0.2613240418118467, 0.8888888888888888),
    (0.2682926829268293, 0.8842592592592593),
    (0.27177700348432055, 0.8796296296296297),
    (0.27526132404181186, 0.875),
    (0.28222996515679444, 0.8703703703703705),
    (0.2857142857142857, 0.8657407407407408),
    (0.289198606271777, 0.8611111111111112),
    (0.2926829268292683, 0.8564814814814815),
    (0.2961672473867596, 0.8518518518518519),
    (0.29965156794425085, 0.8472222222222222),
    (0.30313588850174217, 0.8425925925925927),
    (0.30662020905923343, 0.8379629629629629),
    (0.313588850174216, 0.8287037037037036),
    (0.3205574912891986, 0.8194444444444444),
    (0.32752613240418116, 0.8101851851851852),
    (0.3344947735191638, 0.8009259259259259),
    (0.34146341463414637, 0.7916666666666667),
    (0.34843205574912894, 0.7777777777777778),
    (0.3554006968641115, 0.7685185185185186),
    (0.3623693379790941, 0.7592592592592592),
    (0.3693379790940767, 0.7453703703703703),
    (0.37630662020905925, 0.7361111111111112),
    (0.3797909407665505, 0.7268518518518519),
    (0.3867595818815331, 0.712962962962963),
    (0.39372822299651566, 0.7037037037037037),
    (0.397212543554007, 0.6944444444444445),
    (0.40418118466898956, 0.6805555555555555),
    (0.41114982578397213, 0.6666666666666666),
    (0.4181184668989547, 0.6527777777777778),
    (0.4250871080139373, 0.638888888888889),
    (0.43205574912891986, 0.625),
    (0.43902439024390244, 0.611111111111111),
    (0.445993031358885, 0.5972222222222222),
    (0.4529616724738676, 0.5833333333333334),
    (0.4564459930313589, 0.5740740740740742),
    (0.4634146341463415, 0.5601851851851851),
    (0.47038327526132406, 0.5462962962962963),
    (0.4738675958188153, 0.5370370370370371),
    (0.4808362369337979, 0.5231481481481481),
    (0.4878048780487805, 0.5092592592592593),
    (0.49477351916376305, 0.4953703703703703),
    (0.49825783972125437, 0.4861111111111111),
    (0.5052264808362369, 0.47222222222222227),
    (0.5121951219512195, 0.45833333333333326),
    (0.519163763066202, 0.4444444444444444),
    (0.5261324041811847, 0.4305555555555556),
    (0.5331010452961672, 0.41666666666666663),
    (0.5400696864111498, 0.4027777777777778),
    (0.5470383275261324, 0.38888888888888895),
    (0.554006968641115, 0.375),
    (0.5609756097560976, 0.36111111111111116),
    (0.5679442508710801, 0.34722222222222215),
    (0.5749128919860628, 0.3333333333333333),
    (0.5818815331010453, 0.3194444444444445),
    (0.5888501742160279, 0.3055555555555555),
    (0.5993031358885017, 0.2870370370370371),
    (0.6062717770034843, 0.2731481481481481),
    (0.6167247386759582, 0.25462962962962965),
    (0.627177700348432, 0.23611111111111105),
    (0.6411149825783972, 0.212962962962963),
    (0.6585365853658537, 0.1898148148148148),
    (0.6759581881533101, 0.16666666666666674),
    (0.6968641114982579, 0.13888888888888892),
    (0.7282229965156795, 0.1064814814814815),
    (0.7909407665505227, 0.05555555555555562),
    (1.0, 0.0),
];
