use super::keyframes::{Channel, Keyframes, Playing, Settling};
use super::theme::{Ink, Rgba, Theme};
use crate::hashing::Map;
use crate::layout::page::PageLayout;
use crate::layout::tree::{Kind, bit};
use crate::model::Frame;
use loom_motion::Curve;
use std::sync::Arc;

pub(crate) const FRAME: f64 = 1.0 / 60.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Motions {
    pub duration: f64,
    pub curve: Option<Curve>,
    pub color: Option<Curve>,
    pub keyframes: Option<Arc<Keyframes>>,
    pub scrub: Option<f64>,
}

impl Motions {
    pub(crate) fn moves(&self) -> Option<Curve> {
        let plain = || Curve::named("default", self.duration, 0.0);
        (self.duration > 0.0).then(|| self.curve.unwrap_or_else(plain))
    }
}

fn blend(from: f64, to: f64, by: f64) -> f64 {
    from + (to - from) * by
}

pub(crate) fn nearest_turn(angle: f64) -> f64 {
    let rest = angle % 360.0;
    let half = rest.abs() * 2.0;
    let is_odd = (angle / 360.0).trunc() % 2.0 != 0.0;
    if half > 360.0 || half == 360.0 && is_odd { rest - 360.0_f64.copysign(rest) } else { rest }
}

pub(crate) trait Blended: Copy + PartialEq {
    fn blended(self, to: Self, by: f64) -> Self;
}

impl Blended for f64 {
    fn blended(self, to: Self, by: f64) -> Self {
        blend(self, to, by)
    }
}

impl<const N: usize> Blended for [f64; N] {
    fn blended(self, to: Self, by: f64) -> Self {
        std::array::from_fn(|at| blend(self[at], to[at], by))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Lengths<const N: usize>([f64; N]);

impl<const N: usize> Blended for Lengths<N> {
    fn blended(self, to: Self, by: f64) -> Self {
        Self(self.0.blended(to.0, by).map(|length| length.max(0.0)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub scale: [f64; 2],
    pub angle: f64,
    pub offset: [f64; 2],
}

impl Turn {
    pub const STILL: Self = Self { scale: [1.0; 2], angle: 0.0, offset: [0.0; 2] };
}

impl Blended for Turn {
    fn blended(self, to: Self, by: f64) -> Self {
        Self {
            scale: self.scale.blended(to.scale, by),
            angle: self.angle + nearest_turn(to.angle - self.angle) * by,
            offset: self.offset.blended(to.offset, by),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Tone {
    pub ink: Ink,
    pub color: Option<Rgba>,
}

impl Tone {
    pub const NONE: Self = Self { ink: Ink::NONE, color: None };
}

impl PartialEq for Tone {
    fn eq(&self, other: &Self) -> bool {
        self.ink == other.ink
    }
}

impl Blended for Tone {
    fn blended(self, to: Self, by: f64) -> Self {
        let hidden = |color: Rgba| [color[0], color[1], color[2], 0.0];
        let Some(mut from) = self.color.or(to.color.map(hidden)) else { return to };
        let Some(mut end) = to.color.or(self.color.map(hidden)) else { return to };
        if from[3] == 0.0 {
            from = hidden(end);
        }
        if end[3] == 0.0 {
            end = hidden(from);
        }
        Self { ink: to.ink, color: Some(from.blended(end, by.clamp(0.0, 1.0))) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShownShadow {
    pub ink: Ink,
    pub opacity: f64,
    pub radius: f64,
    pub offset: [f64; 2],
    pub follows_content: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub frame: Frame,
    pub opacity: f64,
    pub turn: Turn,
    pub radii: [f64; 4],
    pub fill: Tone,
    pub border: f64,
    pub edge: Tone,
    pub shadow: Option<ShownShadow>,
    pub blur: Option<f64>,
    pub trim: Option<[f64; 2]>,
    pub line_width: Option<f64>,
    pub phase: Option<f64>,
    pub shadow_opacity: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
struct Pace {
    curve: Curve,
    start: f64,
}

impl Pace {
    fn new(mut curve: Curve, start: f64) -> Self {
        let playing = curve.playing_duration();
        if playing < f64::from(f32::MAX) {
            curve.duration = playing;
        }
        Self { curve, start }
    }

    fn is_over(&self, now: f64) -> bool {
        now - self.start >= self.curve.delay + self.curve.duration
    }

    fn progress(&self, now: f64) -> f64 {
        self.curve.progress(now - self.start)
    }
}

#[derive(Clone, Copy, Debug)]
struct Track<T> {
    target: T,
    start: Option<(T, Pace)>,
}

impl<T: Blended> Track<T> {
    fn new(target: T) -> Self {
        Self { target, start: None }
    }

    fn value(&self, now: f64) -> T {
        let Some((from, pace)) = &self.start else { return self.target };
        from.blended(self.target, pace.progress(now))
    }

    fn aim(&mut self, target: T, pace: Option<Pace>, now: f64) -> T {
        if self.start.is_some_and(|(_, pace)| pace.is_over(now)) {
            self.start = None;
        }
        if target != self.target {
            self.start = pace.map(|pace| (self.value(now), pace));
        }
        self.target = target;
        self.value(now)
    }

    fn runs(&self) -> bool {
        self.start.is_some()
    }
}

#[derive(Clone, Copy, Debug)]
struct MovingShadow {
    plan: Option<ShownShadow>,
    opacity: Track<f64>,
    radius: Track<f64>,
    offset: Track<[f64; 2]>,
}

impl MovingShadow {
    fn new(plan: Option<ShownShadow>) -> Self {
        Self {
            plan,
            opacity: Track::new(plan.map_or(0.0, |plan| plan.opacity)),
            radius: Track::new(plan.map_or(0.0, |plan| plan.radius)),
            offset: Track::new(plan.map_or([0.0; 2], |plan| plan.offset)),
        }
    }

    fn runs(&self) -> bool {
        self.opacity.runs() || self.radius.runs() || self.offset.runs()
    }

    fn aim(
        &mut self,
        next: Option<ShownShadow>,
        dress: Option<Pace>,
        fading: Option<Pace>,
        now: f64,
    ) -> Option<ShownShadow> {
        if self.plan.is_none() && next.is_none() {
            return None;
        }
        let strength = self.opacity.aim(next.map_or(0.0, |next| next.opacity), fading, now);
        let kept = if self.opacity.runs() { self.plan } else { None };
        let Some(mut shown) = next.or(kept) else {
            *self = Self::new(None);
            return None;
        };
        let glide = self.plan.and(dress);
        self.plan = Some(shown);
        shown.offset = self.offset.aim(shown.offset, glide, now);
        shown.radius = self.radius.aim(shown.radius, glide, now).max(0.0);
        shown.opacity = f64::from((strength as f32).clamp(0.0, 1.0));
        Some(shown)
    }
}

pub(crate) struct Motion {
    paint: u32,
    shown: Option<Shown>,
    center: Track<[f64; 2]>,
    size: Track<Lengths<2>>,
    opacity: Track<f64>,
    turn: Track<Turn>,
    radii: Track<Lengths<4>>,
    fill: Track<Tone>,
    border: Track<f64>,
    edge: Track<Tone>,
    blur: Track<f64>,
    trim: Track<[f64; 2]>,
    shadow: MovingShadow,
    playing: Option<Playing>,
    settling: Option<Settling>,
    settled: bool,
}

const WHOLE: [f64; 2] = [0.0, 1.0];

impl Motion {
    fn new(shown: &Shown, traits: &Traits, paint: u32) -> Self {
        let Frame { x, y, width, height } = shown.frame;
        Self {
            paint,
            shown: None,
            center: Track::new([x + width / 2.0, y + height / 2.0]),
            size: Track::new(Lengths([width, height])),
            opacity: Track::new(shown.opacity),
            turn: Track::new(shown.turn),
            radii: Track::new(Lengths(shown.radii)),
            fill: Track::new(shown.fill),
            border: Track::new(shown.border),
            edge: Track::new(shown.edge),
            blur: Track::new(traits.blur),
            trim: Track::new(traits.trim),
            shadow: MovingShadow::new(shown.shadow),
            playing: None,
            settling: None,
            settled: false,
        }
    }

    fn runs(&self) -> bool {
        self.center.runs()
            || self.size.runs()
            || self.opacity.runs()
            || self.turn.runs()
            || self.radii.runs()
            || self.fill.runs()
            || self.border.runs()
            || self.edge.runs()
            || self.blur.runs()
            || self.trim.runs()
            || self.shadow.runs()
    }

    fn aim(&mut self, model: &Shown, traits: &Traits, move_by: Option<Pace>, color_by: Option<Pace>, now: f64) -> Shown {
        let mut shown = *model;
        let Frame { x, y, width, height } = model.frame;
        let size = self.size.aim(Lengths([width, height]), move_by, now).0;
        let center = self.center.aim([x + width / 2.0, y + height / 2.0], move_by, now);
        if self.size.runs() || self.center.runs() {
            let [width, height] = size;
            shown.frame = Frame { x: center[0] - width / 2.0, y: center[1] - height / 2.0, width, height };
        }
        shown.opacity = self.opacity.aim(model.opacity, move_by, now).clamp(0.0, 1.0);
        shown.turn = self.turn.aim(model.turn, move_by, now);
        shown.radii = self.radii.aim(Lengths(model.radii), move_by, now).0;
        shown.fill = self.fill.aim(model.fill, color_by, now);
        shown.border = self.border.aim(model.border, move_by, now).max(0.0);
        shown.edge = self.edge.aim(model.edge, color_by, now);
        let blur = self.blur.aim(traits.blur, move_by, now);
        if self.blur.runs() {
            shown.blur = Some(blur.max(0.0));
        }
        shown.shadow = self.shadow.aim(model.shadow, move_by, color_by, now);
        let trim = self.trim.aim(traits.trim, move_by, now);
        shown.trim = self.trim.runs().then_some(trim);
        shown
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Stage {
    pub time: f64,
    pub media_offset: f64,
    pub reduces_motion: bool,
    pub is_tracking: bool,
}

impl Stage {
    pub fn at(time: f64) -> Self {
        Self { time, media_offset: 0.0, reduces_motion: false, is_tracking: false }
    }
}

#[derive(Default)]
pub(crate) struct Movers {
    motions: Map<u32, Box<Motion>>,
    paint: u32,
    painted: usize,
    size: [f64; 2],
    is_still: bool,
}

impl Movers {
    pub fn begin(&mut self, size: [f64; 2]) {
        if self.painted < self.motions.len() {
            let paint = self.paint;
            self.motions.retain(|_, motion| motion.paint == paint);
        }
        self.painted = 0;
        self.paint = self.paint.wrapping_add(1);
        self.is_still = size != self.size;
        self.size = size;
    }

    pub fn shown(&self, e: u32) -> Option<Shown> {
        self.motions.get(&e).filter(|motion| motion.paint == self.paint)?.shown
    }

    pub fn forget(&mut self, e: u32) {
        if self.motions.remove(&e).is_some_and(|motion| motion.paint == self.paint) {
            self.painted -= 1;
        }
    }
}

pub(crate) struct Traits {
    pub is_shape: bool,
    pub is_path: bool,
    pub is_svg: bool,
    pub is_line: bool,
    pub has_dash: bool,
    pub is_mirrored: bool,
    pub flips: bool,
    pub anchor: [f64; 2],
    pub moves_anchor: bool,
    pub blur: f64,
    pub trim: [f64; 2],
}

impl Traits {
    fn sees(&self, channel: Channel, has_shadow: bool) -> bool {
        match channel {
            Channel::ShadowOpacity => has_shadow,
            Channel::DashPhase => self.is_line && self.has_dash,
            channel if channel.is_line() => self.is_line,
            _ => true,
        }
    }
}

fn held(origin: f64, length: f64, shown: Option<f64>, anchor: f64, moves_anchor: bool) -> (f64, f64) {
    let Some(shown) = shown else { return (origin, length) };
    let shown = shown.max(0.0);
    let shift = if moves_anchor { (shown - length) * anchor } else { 0.0 };
    (origin + (length - shown) * anchor + shift, shown)
}

fn play(playing: &Playing, traits: &Traits, shown: &mut Shown, theme: &Theme, blur_limit: f64, progress: f64) -> bool {
    let has_shadow = shown.shadow.is_some();
    let sees = |channel| traits.sees(channel, has_shadow);
    let has_colors = playing.has_colors(traits.is_shape);
    if !has_colors && !playing.has(sees) {
        return false;
    }
    let sample = |channel| if sees(channel) { playing.value(channel, progress) } else { None };
    if traits.is_line {
        if let Some(width) = sample(Channel::LineWidth) {
            if traits.is_path {
                shown.border = width.max(0.0);
            } else {
                shown.line_width = Some(width.max(0.0));
            }
        }
        shown.phase = sample(Channel::DashPhase);
        let (start, end) = (sample(Channel::StrokeStart), sample(Channel::StrokeEnd));
        if start.is_some() || end.is_some() {
            let base = if traits.is_path || traits.is_svg { traits.trim } else { WHOLE };
            let [from, to] = shown.trim.unwrap_or(base);
            shown.trim = Some([start.unwrap_or(from), end.unwrap_or(to)]);
        }
    }
    if let Some(blur) = sample(Channel::Blur) {
        shown.blur = Some(blur.clamp(0.0, blur_limit));
    }
    shown.shadow_opacity = sample(Channel::ShadowOpacity).map(|opacity| opacity.clamp(0.0, 1.0));
    if let Some(angle) = sample(Channel::Rotation) {
        shown.turn.angle = angle;
    }
    let scale = sample(Channel::Scale);
    if let Some(across) = sample(Channel::ScaleX).or(scale) {
        shown.turn.scale[0] = if traits.flips { -across } else { across };
    }
    if let Some(down) = sample(Channel::ScaleY).or(scale) {
        shown.turn.scale[1] = down;
    }
    let (width, height) = (sample(Channel::Width), sample(Channel::Height));
    let Frame { x, y, .. } = shown.frame;
    let (x, across) = held(x, shown.frame.width, width, traits.anchor[0], traits.moves_anchor);
    let (y, down) = held(y, shown.frame.height, height, traits.anchor[1], traits.moves_anchor);
    shown.frame = Frame { x, y, width: across, height: down };
    if let Some(radius) = sample(Channel::CornerRadius) {
        shown.radii = [radius.max(0.0); 4];
    }
    if has_colors && let Some(color) = playing.color(traits.is_shape, progress, theme) {
        shown.fill.color = Some(color);
    }
    if let Some(opacity) = sample(Channel::Opacity) {
        shown.opacity = opacity.clamp(0.0, 1.0);
    }
    if let Some(across) = sample(Channel::X) {
        shown.turn.offset[0] = if traits.is_mirrored { -across } else { across };
    }
    if let Some(down) = sample(Channel::Y) {
        shown.turn.offset[1] = down;
    }
    true
}

fn settle(settling: &Settling, shown: &mut Shown, now: f64) -> bool {
    let Some(share) = settling.share(now) else { return false };
    if settling.moves(Channel::Opacity) {
        shown.opacity = blend(settling.opacity, shown.opacity, share);
    }
    for (axis, channel) in [Channel::X, Channel::Y].into_iter().enumerate() {
        if settling.moves(channel) {
            shown.turn.offset[axis] = blend(settling.offset[axis], shown.turn.offset[axis], share);
        }
    }
    if settling.moves(Channel::Rotation) {
        shown.turn.angle = blend(nearest_turn(settling.angle), nearest_turn(shown.turn.angle), share);
    }
    for (axis, channel) in [Channel::ScaleX, Channel::ScaleY].into_iter().enumerate() {
        if settling.moves(Channel::Scale) || settling.moves(channel) {
            shown.turn.scale[axis] = blend(settling.scale[axis], shown.turn.scale[axis], share);
        }
    }
    true
}

impl PageLayout {
    pub(crate) fn traits(&self, e: u32, kind: Kind) -> Traits {
        let node = self.layout.tree.n(e);
        let effects = self.effects.get(&e);
        let paint = &self.paints[e as usize];
        let is_path = effects.is_some_and(|effects| effects.path.is_some());
        let is_svg = kind == Kind::Svg && (paint.vector as usize) < self.pictures;
        let is_right_to_left = node.has(bit::RTL);
        let anchor = effects.and_then(|effects| effects.anchor);
        let line = effects.map(|effects| &effects.line);
        let has_dash = line.is_some_and(|line| !line.dash.is_empty());
        Traits {
            is_shape: matches!(kind, Kind::Rect | Kind::Circle | Kind::Divider) || is_path,
            is_path,
            is_svg,
            is_line: is_path || is_svg || paint.border > 0.0 && has_dash,
            has_dash,
            is_mirrored: node.has(bit::MIRRORED),
            flips: is_right_to_left && self.poses.get(&e).is_some_and(|pose| pose.flips),
            anchor: anchor.map_or([0.5; 2], |anchor| anchor.unit(is_right_to_left)),
            moves_anchor: anchor.is_none(),
            blur: effects.map_or(0.0, |effects| effects.blur),
            trim: line.and_then(|line| line.trim).unwrap_or(WHOLE),
        }
    }

    pub(crate) fn moving(&mut self, e: u32, kind: Kind, model: &Shown, stage: &Stage) -> Option<(Shown, Option<f64>)> {
        let moving = self.advance(e, kind, model, stage);
        if let Some(motion) = self.movers.motions.get_mut(&e) {
            motion.shown = moving.map(|(shown, _)| shown);
        }
        moving
    }

    fn advance(&mut self, e: u32, kind: Kind, model: &Shown, stage: &Stage) -> Option<(Shown, Option<f64>)> {
        let motions = self.effects.get(&e)?.motions.clone()?;
        let traits = self.traits(e, kind);
        let blur_limit = self.limits.blur;
        let (theme, movers) = (&self.theme, &mut self.movers);
        let now = stage.time;
        let is_still = movers.is_still || stage.is_tracking;
        let paint = movers.paint;
        let mut is_new = false;
        let motion = movers.motions.entry(e).or_insert_with(|| {
            is_new = true;
            Box::new(Motion::new(model, &traits, paint))
        });
        if is_new || motion.paint != paint {
            movers.painted += 1;
        }
        motion.paint = paint;
        let mut shown = *model;
        if !is_new {
            let move_by = motions.moves().filter(|_| !is_still);
            let color_by = motions.color.or(move_by).filter(|_| !is_still);
            let pace = |curve: Option<Curve>| curve.map(|curve| Pace::new(curve, now));
            shown = motion.aim(model, &traits, pace(move_by), pace(color_by), now);
        }
        let mut wake = motion.runs().then_some(FRAME);
        if stage.reduces_motion {
            (motion.playing, motion.settling, motion.settled) = (None, None, false);
            return wake.is_some().then_some((shown, wake));
        }
        let aimed = shown;
        if motion.settling.is_some_and(|settling| !settle(&settling, &mut shown, now)) {
            motion.settling = None;
        }
        let next = motions.keyframes.as_ref();
        let is_same = match (&motion.playing, next) {
            (Some(old), Some(next)) => Arc::ptr_eq(&old.source, next) || *old.source == **next,
            (None, None) => true,
            _ => false,
        };
        if !is_same {
            if let Some(old) = motion.playing.take() {
                let mut left = shown;
                let progress = motions.scrub.or_else(|| old.progress(now));
                let plays = progress.is_some_and(|u| play(&old, &traits, &mut left, theme, blur_limit, u));
                let settling = Settling::leaving(&old.source, now).filter(|_| plays && !is_still);
                motion.settling = settling.map(|settling| Settling {
                    opacity: left.opacity,
                    scale: left.turn.scale,
                    angle: left.turn.angle,
                    offset: left.turn.offset,
                    ..settling
                });
                shown = aimed;
                if let Some(settling) = &motion.settling {
                    settle(settling, &mut shown, now);
                }
            }
            motion.playing = next.map(|next| Playing::new(next, now, stage.media_offset));
        }
        let mut is_scrubbed = false;
        if let Some(playing) = &motion.playing {
            let progress = motions.scrub.or_else(|| playing.progress(now));
            let has_shadow = shown.shadow.is_some();
            if let Some(progress) = progress
                && play(playing, &traits, &mut shown, theme, blur_limit, progress)
            {
                is_scrubbed = motions.scrub.is_some();
                if !is_scrubbed && wake.is_none() {
                    let rest = playing.rest(now, |channel| traits.sees(channel, has_shadow));
                    wake = Some(rest.unwrap_or(0.0).max(FRAME));
                } else if !is_scrubbed {
                    wake = Some(FRAME);
                }
            }
        }
        if motion.settling.is_some() {
            wake = Some(FRAME);
        }
        (wake.is_some() || is_scrubbed).then_some((shown, wake))
    }

    pub(crate) fn begin_motion(&mut self, size: [f64; 2]) {
        self.movers.begin(size);
    }
}
