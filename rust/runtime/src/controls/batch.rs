use super::{
    Point,
    gesture::{DragGesture, DragReport, FingerDrag, FingerEvent, FingerStep, Reach},
    hit::{Hit, HitTree, HitWalk},
    keyboard::{FocusOrder, KeyResult, focused_key},
    pointer::PointerPress,
    scroll::ScrollPosition,
    tracking::{SliderInput, Tracking},
    wheel::{Phase, ScrollOutcome, ScrollRoute},
    widgets::{Control, Kind},
};
use crate::model::ActionId;

#[derive(Clone, Copy, Default)]
pub struct Target {
    pub control: Control,
    pub toggled: bool,
    pub scrub_hover: bool,
    pub checks_window: bool,
    pub rtl: bool,
    pub mirrored_coordinates: bool,
    pub on_hover: Option<ActionId>,
    pub hover_point: bool,
    pub on_scroll: Option<ActionId>,
    pub on_drag: Option<ActionId>,
    pub on_press: Option<ActionId>,
    pub on_double_tap: Option<ActionId>,
    pub on_magnify: Option<ActionId>,
    pub on_rotate: Option<ActionId>,
    pub drag_threshold: Option<f64>,
    pub yields_to_controls: bool,
    pub is_scroll_control: bool,
    pub scroll: Option<ScrollPosition>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pinch {
    Magnify,
    Rotate,
}

impl Pinch {
    fn action(self, t: Target) -> Option<ActionId> {
        match self {
            Self::Magnify => t.on_magnify,
            Self::Rotate => t.on_rotate,
        }
    }
}

#[derive(Default, Clone, Copy)]
struct PinchTarget {
    resolved: bool,
    instance: Option<u32>,
}

pub struct Scene<'a> {
    pub sliders: &'a mut [SliderInput],
    pub scale: f64,
    pub tree: HitTree<'a>,
    pub targets: &'a mut [Target],
    pub focus_order: &'a [u32],
    pub root: u32,
}

#[derive(Clone, Copy, Debug)]
pub enum Input<'a> {
    Press {
        point: Point,
    },
    ClickPress {
        point: Point,
        clicks: u32,
    },
    MovePress {
        point: Point,
        threshold: f64,
    },
    CheckHold {
        point: Point,
        window_hit: bool,
        shown: bool,
    },
    Release {
        point: Point,
        window_local: Option<Point>,
        cancelled: bool,
    },
    CancelPress,
    DragBegin {
        point: Point,
    },
    DragMove {
        point: Point,
        threshold: f64,
        modifiers: u32,
    },
    DragEnd {
        point: Point,
        threshold: f64,
        modifiers: u32,
    },
    PressHandlerBegin {
        point: Point,
        replacing: bool,
    },
    PressHandlerEnd {
        point: Option<Point>,
    },
    CancelScroll,
    DoubleTap {
        point: Point,
        clicks: u32,
    },
    Pinch {
        kind: Pinch,
        point: Point,
        phase: Phase,
        amount: f64,
    },
    CancelPinches,

    Hover {
        point: Point,
        leave_local: Option<Point>,
        content_changed: bool,
    },
    Finger {
        event: FingerEvent,
        point: Point,
        reach: Reach,
    },
    Wheel {
        point: Point,
        dx: f64,
        dy: f64,
        phase: Phase,
        momentum: Phase,
        precise: bool,
        modifiers: u32,
        inverted: bool,
    },
    ScrollBy {
        instance: u32,
        distance: f64,
    },
    Focus(Option<u32>),
    Traverse {
        forward: bool,
    },
    Key(&'a str),
    Detached(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct TimedInput<'a> {
    pub time: f64,
    pub event: Input<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Slider {
        instance: u32,
        value: f64,
    },
    Scrub {
        instance: u32,
        action: ActionId,
        phase: super::tracking::Phase,
        value: Option<f64>,
    },
    Preview {
        instance: u32,
        fraction: Option<f64>,
    },
    EndSwitchPreview {
        instance: u32,
    },
    SwitchPreview {
        instance: u32,
        side: bool,
        offset: f64,
    },
    Turn {
        instance: u32,
        side: bool,
        center: Point,
    },
    Focus(Option<u32>),
    DoubleTap {
        instance: u32,
        action: ActionId,
        local: Point,
    },
    Pinch {
        kind: Pinch,
        instance: u32,
        action: ActionId,
        amount: f64,
        local: Point,
        ended: bool,
        cancelled: bool,
    },
    Activate {
        instance: u32,
        local: Option<Point>,
    },
    Adjust {
        instance: u32,
        direction: i32,
    },
    Hold {
        instance: u32,
        action: ActionId,
    },
    Hover {
        instance: u32,
        action: ActionId,
        inside: bool,
        local: Option<Point>,
    },
    SearchHoverAgain,
    Finger(FingerStep),
    Scroll {
        instance: u32,
        offset: f64,
        sticks_to_bottom: bool,
    },
    Wheel {
        instance: u32,
        action: ActionId,
        delta: Point,
        local: Point,
        phase: Phase,
        momentum: Phase,
        time: f64,
        precise: bool,
        modifiers: u32,
        inverted: bool,
    },
    Consumed,
    Drag {
        instance: u32,
        action: ActionId,
        report: DragReport,
    },
    PressHandler {
        instance: u32,
        action: ActionId,
        pressed: bool,
        local: Point,
    },
}

struct Press {
    tracking: Tracking,
    instance: u32,
    state: PointerPress,
    due: Option<f64>,
}

#[derive(Default)]
pub struct Controls {
    scrub: super::seek::ScrubState,
    walk: HitWalk,
    press: Option<Press>,
    hover: Option<u32>,
    hover_point: Point,
    scroll: ScrollRoute,
    scroll_point: Point,
    pinch_point: Point,
    pinches: [PinchTarget; 2],
    drag: Option<DragGesture>,
    press_handler: Option<(u32, Point)>,
    finger: FingerDrag,
    pub focus: Option<u32>,
    changes: Vec<Change>,
}

impl Controls {
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    fn hit(
        &mut self,
        scene: &Scene<'_>,
        p: Point,
        check: impl Fn(u32, Target) -> bool,
    ) -> Option<Hit> {
        self.walk.first(&scene.tree, scene.root, p, |h| {
            scene
                .targets
                .get(h.instance as usize)
                .is_some_and(|t| check(h.instance, *t))
        })
    }

    pub fn batch<'a>(
        &'a mut self,
        scene: &mut Scene<'_>,
        events: &[TimedInput<'_>],
    ) -> &'a [Change] {
        self.changes.clear();
        for input in events {
            match input.event {
                Input::Press { point } | Input::ClickPress { point, .. } => {
                    self.cancel_tracking(scene);
                    let clicks = if let Input::ClickPress { clicks, .. } = input.event {
                        clicks
                    } else {
                        1
                    };
                    if let Some(hit) = self.hit(scene, point, |_, t| t.control.interactive()) {
                        let t = scene.targets[hit.instance as usize];
                        let state = PointerPress::new(t.control, point, t.checks_window);
                        let tracking = match t.control.kind {
                            Kind::Toggle if !t.control.disabled => Tracking::Switch(
                                super::widgets::ToggleDrag::new(hit.point, t.toggled, t.toggled),
                            ),
                            Kind::Slider => {
                                let Some(slider) = SliderInput::find(scene.sliders, hit.instance)
                                else {
                                    continue;
                                };
                                let mut p = hit.point;
                                if t.control.mirrored {
                                    p.x = scene.tree.nodes[hit.instance as usize].frame.width - p.x;
                                }
                                let Some(slide) = slider.press(
                                    p,
                                    clicks,
                                    scene.scale,
                                    &mut self.scrub,
                                    &mut self.changes,
                                ) else {
                                    continue;
                                };
                                Tracking::Slider(slide)
                            }
                            _ => Tracking::None,
                        };
                        self.press = Some(Press {
                            tracking,
                            instance: hit.instance,
                            state,
                            due: t.control.hold_delay(0.35).map(|delay| input.time + delay),
                        });
                        if state.activates_on_press && t.control.can_activate() {
                            self.changes.push(Change::Activate {
                                instance: hit.instance,
                                local: Some(hit.point),
                            });
                        }
                    }
                }
                Input::MovePress { point, threshold } => {
                    if let Some(press) = &mut self.press {
                        press.state.travel.move_to(point, threshold);
                        let id = press.instance;
                        if let Some(&t) = scene.targets.get(id as usize)
                            && !matches!(press.tracking, Tracking::None)
                            && let Some(mut p) =
                                self.walk.local_point(&scene.tree, scene.root, id, point)
                        {
                            let frame = scene.tree.nodes[id as usize].frame;
                            if let Tracking::Slider(slide) = &mut press.tracking {
                                if t.control.mirrored {
                                    p.x = frame.width - p.x;
                                }
                                if let Some(slider) = SliderInput::find(scene.sliders, id) {
                                    slide.moved(slider, p, &mut self.scrub, &mut self.changes);
                                }
                            } else {
                                press.tracking.toggle(
                                    id,
                                    t,
                                    Point {
                                        x: frame.width,
                                        y: frame.height,
                                    },
                                    p,
                                    &mut self.changes,
                                );
                            }
                        }
                    }
                }
                Input::CheckHold {
                    point,
                    window_hit,
                    shown,
                } => {
                    if let Some(press) = &mut self.press
                        && press.due.is_some_and(|time| input.time >= time)
                    {
                        press.due = None;
                        if press.state.travel.allows_long_press(point)
                            && (!press.state.checks_window_hit || window_hit)
                            && let Some(t) = scene.targets.get(press.instance as usize)
                            && let Some(action) = press.state.hold(t.control, shown)
                        {
                            if t.control.delay.is_some()
                                && let Some(drag) = self.drag.as_mut()
                            {
                                let mut id = press.instance;
                                loop {
                                    if id == drag.instance {
                                        drag.active = true;
                                        break;
                                    }
                                    let Some(parent) = scene
                                        .tree
                                        .nodes
                                        .get(id as usize)
                                        .and_then(|n| n.parent)
                                        .filter(|p| *p < id)
                                    else {
                                        break;
                                    };
                                    id = parent;
                                }
                            }
                            self.changes.push(Change::Hold {
                                instance: press.instance,
                                action,
                            });
                        }
                    }
                }
                Input::Release {
                    point,
                    window_local,
                    cancelled,
                } => {
                    let Some(press) = self.press.take() else {
                        continue;
                    };
                    let Some(t) = scene.targets.get(press.instance as usize) else {
                        continue;
                    };
                    let c = t.control;
                    let id = press.instance;
                    if let Tracking::Slider(slide) = press.tracking {
                        if let Some(slider) = SliderInput::find(scene.sliders, id) {
                            let local = if cancelled {
                                None
                            } else {
                                self.walk
                                    .local_point(&scene.tree, scene.root, id, point)
                                    .map(|mut p| {
                                        if c.mirrored {
                                            p.x = scene.tree.nodes[id as usize].frame.width - p.x;
                                        }
                                        p
                                    })
                            };
                            slide.finish(slider, local, &mut self.scrub, &mut self.changes);
                        }
                        continue;
                    }
                    if matches!(&press.tracking,Tracking::Switch(d) if d.dragged) {
                        self.changes.push(Change::EndSwitchPreview { instance: id });
                    }
                    if cancelled
                        || press.state.held
                        || press.state.activates_on_press
                        || !c.can_activate()
                    {
                        continue;
                    }
                    if let Some(node) = scene.tree.nodes.get(id as usize)
                        && press.tracking.release_toggle(
                            id,
                            *t,
                            Point {
                                x: node.frame.width,
                                y: node.frame.height,
                            },
                            &mut self.changes,
                        )
                    {
                        continue;
                    }
                    if matches!(
                        c.kind,
                        Kind::Field
                            | Kind::Segments
                            | Kind::Slider
                            | Kind::StepSlider
                            | Kind::ChartPreview
                    ) {
                        continue;
                    }
                    if press.state.travel.is_drag
                        && (c.kind != Kind::Toggle || c.disabled)
                        && c.kind != Kind::ChartLegend
                    {
                        continue;
                    }
                    let local = if press.state.checks_window_hit {
                        window_local
                    } else {
                        self.hit(scene, point, |id, _| id == press.instance)
                            .map(|h| h.point)
                    };
                    if local.is_some() {
                        self.changes.push(Change::Activate {
                            instance: press.instance,
                            local,
                        });
                    }
                }
                Input::DragBegin { point } => {
                    self.drag = None;
                    if let Some(hit) = self.hit(scene, point, |_, t| {
                        t.on_drag.is_some() && !t.control.disabled
                    }) && !self.yields(scene, hit.instance, point, false)
                    {
                        self.drag = Some(DragGesture::new(
                            hit.instance,
                            point,
                            hit.point,
                            Some(input.time),
                        ));
                    }
                }
                Input::DragMove {
                    point,
                    threshold,
                    modifiers,
                }
                | Input::DragEnd {
                    point,
                    threshold,
                    modifiers,
                } => {
                    let ended = matches!(input.event, Input::DragEnd { .. });
                    if let Some(drag) = &mut self.drag
                        && let Some(t) = scene.targets.get(drag.instance as usize)
                        && let Some(node) = scene.tree.nodes.get(drag.instance as usize)
                        && let Some(action) = t.on_drag
                        && let Some(report) = drag.sample(
                            point,
                            t.drag_threshold.unwrap_or(threshold),
                            ended,
                            input.time,
                            node.frame.width,
                            t.rtl,
                            modifiers,
                        )
                    {
                        self.changes.push(Change::Drag {
                            instance: drag.instance,
                            action,
                            report,
                        });
                        if !ended && let Some(press) = &mut self.press {
                            press.due = None;
                        }
                    }
                    if ended {
                        self.drag = None;
                    }
                }
                Input::PressHandlerBegin { point, replacing } => {
                    if self.press_handler.is_some() && !replacing {
                        continue;
                    }
                    if replacing {
                        self.end_press_handler(scene, None);
                    }
                    if let Some(hit) = self.hit(scene, point, |_, t| {
                        t.on_press.is_some() && !t.control.disabled
                    }) && !self.yields(scene, hit.instance, point, false)
                        && let Some(action) = scene.targets[hit.instance as usize].on_press
                    {
                        self.press_handler = Some((hit.instance, point));
                        self.changes.push(Change::PressHandler {
                            instance: hit.instance,
                            action,
                            pressed: true,
                            local: hit.point,
                        });
                    }
                }
                Input::PressHandlerEnd { point } => self.end_press_handler(scene, point),
                Input::DoubleTap { point, clicks } => {
                    if clicks == 2
                        && let Some(hit) = self.hit(scene, point, |_, t| {
                            t.on_double_tap.is_some() && !t.control.disabled
                        })
                        && let Some(action) = scene.targets[hit.instance as usize].on_double_tap
                    {
                        self.changes.push(Change::DoubleTap {
                            instance: hit.instance,
                            action,
                            local: hit.point,
                        });
                    }
                }
                Input::Pinch {
                    kind,
                    point,
                    phase,
                    amount,
                } => self.pinch(scene, kind, point, phase, amount),
                Input::CancelPinches => {
                    self.pinch(
                        scene,
                        Pinch::Magnify,
                        self.pinch_point,
                        Phase::Cancelled,
                        0.,
                    );
                    self.pinch(scene, Pinch::Rotate, self.pinch_point, Phase::Cancelled, 0.);
                }
                Input::CancelScroll => {
                    if let Some(instance) = self.scroll.cancel()
                        && let Some(t) = scene.targets.get(instance as usize)
                        && !t.control.disabled
                        && let Some(action) = t.on_scroll
                        && let Some(local) = self.logical_local(scene, instance, self.scroll_point)
                    {
                        self.changes.push(Change::Wheel {
                            instance,
                            action,
                            delta: Point {
                                x: if t.rtl { -0. } else { 0. },
                                y: 0.,
                            },
                            local,
                            phase: Phase::Cancelled,
                            momentum: Phase::None,
                            time: input.time,
                            precise: true,
                            modifiers: 0,
                            inverted: false,
                        });
                    }
                }
                Input::CancelPress => self.cancel_tracking(scene),
                Input::Hover {
                    point,
                    leave_local,
                    content_changed,
                } => self.hover(scene, point, leave_local, content_changed),
                Input::Finger {
                    event,
                    point,
                    reach,
                } => self.finger.follow(
                    event,
                    point,
                    |_| reach,
                    |s| self.changes.push(Change::Finger(s)),
                ),
                Input::ScrollBy { instance, distance } => {
                    if let Some(s) = scene
                        .targets
                        .get_mut(instance as usize)
                        .and_then(|t| t.scroll.as_mut())
                        && s.move_by(distance)
                    {
                        if let Some(node) = scene.tree.nodes.get_mut(instance as usize) {
                            let offset = node.scroll_offset.get_or_insert_default();
                            if s.horizontal {
                                offset.x = s.value;
                            } else {
                                offset.y = s.value;
                            }
                        }
                        self.changes.push(Change::Scroll {
                            instance,
                            offset: s.value,
                            sticks_to_bottom: s.sticks_to_bottom,
                        });
                    }
                }
                Input::Wheel {
                    point,
                    dx,
                    dy,
                    phase,
                    momentum,
                    precise,
                    modifiers,
                    inverted,
                } => {
                    self.scroll_point = point;
                    let mut route = std::mem::take(&mut self.scroll);
                    let outcome = route.route(phase, momentum, || {
                        self.hit(scene, point, |_, t| {
                            t.on_scroll.is_some() && !t.control.disabled
                        })
                        .filter(|h| !self.yields(scene, h.instance, point, true))
                        .map(|h| h.instance)
                    });
                    self.scroll = route;
                    match outcome {
                        ScrollOutcome::Pass => (),
                        ScrollOutcome::Swallow => self.changes.push(Change::Consumed),
                        ScrollOutcome::Deliver {
                            instance,
                            phase,
                            momentum,
                        } => {
                            if let Some(t) = scene.targets.get(instance as usize)
                                && !t.control.disabled
                                && let Some(action) = t.on_scroll
                            {
                                let Some(mut local) =
                                    self.walk
                                        .local_point(&scene.tree, scene.root, instance, point)
                                else {
                                    continue;
                                };
                                if t.rtl && !t.mirrored_coordinates {
                                    local.x =
                                        scene.tree.nodes[instance as usize].frame.width - local.x;
                                }
                                self.changes.push(Change::Wheel {
                                    instance,
                                    action,
                                    delta: Point {
                                        x: if t.rtl { -dx } else { dx },
                                        y: dy,
                                    },
                                    local,
                                    phase,
                                    momentum,
                                    time: input.time,
                                    precise,
                                    modifiers,
                                    inverted,
                                });
                            }
                        }
                    }
                }
                Input::Focus(next) => {
                    self.set_focus(next.filter(|&i| scene.targets.get(i as usize).is_some()))
                }
                Input::Traverse { forward } => {
                    self.set_focus(FocusOrder::next(scene.focus_order, self.focus, forward))
                }
                Input::Key(key) => {
                    if let Some(instance) = self.focus
                        && let Some(t) = scene.targets.get(instance as usize)
                    {
                        match focused_key(key, t.control) {
                            KeyResult::Pass => (),
                            KeyResult::Clear => self.set_focus(None),
                            KeyResult::Consume => self.changes.push(Change::Consumed),
                            KeyResult::Activate => self.changes.push(Change::Activate {
                                instance,
                                local: None,
                            }),
                            KeyResult::Adjust(direction) => self.changes.push(Change::Adjust {
                                instance,
                                direction,
                            }),
                        }
                    }
                }
                Input::Detached(id) => {
                    self.scroll.forget(id);
                    for pinch in &mut self.pinches {
                        if pinch.instance == Some(id) {
                            pinch.instance = None;
                        }
                    }
                    if self.drag.as_ref().is_some_and(|d| d.instance == id) {
                        self.drag = None;
                    }
                    if self
                        .press_handler
                        .is_some_and(|(instance, _)| instance == id)
                    {
                        self.press_handler = None;
                    }
                    if self
                        .press
                        .as_ref()
                        .is_some_and(|press| press.instance == id)
                    {
                        self.press = None;
                    }
                    if self.hover == Some(id) {
                        self.hover = None;
                    }
                    if self.focus == Some(id) {
                        self.set_focus(None);
                    }
                }
            }
        }
        &self.changes
    }

    fn active_pointer(&self, scene: &Scene<'_>, handles: impl Fn(Target) -> bool) -> Option<u32> {
        [
            self.drag.as_ref().map(|d| d.instance),
            self.press_handler.map(|p| p.0),
        ]
        .into_iter()
        .flatten()
        .find(|&id| {
            scene
                .targets
                .get(id as usize)
                .is_some_and(|t| !t.control.disabled && !t.control.busy && handles(*t))
        })
    }

    pub fn monitors_pinches(&self, scene: &Scene<'_>, in_window: bool) -> bool {
        in_window
            && (self.pinches.iter().any(|p| p.instance.is_some())
                || self
                    .active_pointer(scene, |t| t.on_magnify.is_some() || t.on_rotate.is_some())
                    .is_some())
    }

    fn pinch(&mut self, scene: &Scene<'_>, kind: Pinch, point: Point, phase: Phase, amount: f64) {
        if !self.pinches.iter().any(|p| p.resolved)
            && !scene
                .targets
                .iter()
                .any(|t| t.on_magnify.is_some() || t.on_rotate.is_some())
        {
            return;
        }
        self.pinch_point = point;
        let index = kind as usize;
        let ended = matches!(phase, Phase::Ended | Phase::Cancelled);
        if phase == Phase::Began || phase == Phase::None && !self.pinches[index].resolved {
            let instance = self
                .active_pointer(scene, |t| kind.action(t).is_some())
                .or_else(|| {
                    self.hit(scene, point, |_, t| {
                        kind.action(t).is_some() && !t.control.disabled
                    })
                    .filter(|h| !self.yields(scene, h.instance, point, false))
                    .map(|h| h.instance)
                });
            self.pinches[index] = PinchTarget {
                resolved: true,
                instance,
            };
        }
        let target = self.pinches[index];
        if ended {
            self.pinches[index] = PinchTarget::default();
        }
        if let Some(instance) = target.instance
            && let Some(&t) = scene.targets.get(instance as usize)
            && let Some(action) = kind.action(t)
            && let Some(local) = self.logical_local(scene, instance, point)
        {
            self.changes.push(Change::Pinch {
                kind,
                instance,
                action,
                amount,
                local,
                ended,
                cancelled: phase == Phase::Cancelled,
            });
        }
    }

    fn cancel_tracking(&mut self, scene: &mut Scene<'_>) {
        if let Some(Press {
            instance,
            tracking: Tracking::Switch(d),
            ..
        }) = &self.press
            && d.dragged
        {
            self.changes.push(Change::EndSwitchPreview {
                instance: *instance,
            });
        }
        if let Some(Press {
            instance,
            tracking: Tracking::Slider(slide),
            ..
        }) = self.press.take()
            && let Some(slider) = SliderInput::find(scene.sliders, instance)
        {
            slide.finish(slider, None, &mut self.scrub, &mut self.changes);
        }
    }

    fn end_press_handler(&mut self, scene: &Scene<'_>, point: Option<Point>) {
        let Some((instance, start)) = self.press_handler.take() else {
            return;
        };
        if let Some(action) = scene
            .targets
            .get(instance as usize)
            .and_then(|t| t.on_press)
        {
            let local = self
                .walk
                .local_point(&scene.tree, scene.root, instance, point.unwrap_or(start))
                .unwrap_or_default();
            self.changes.push(Change::PressHandler {
                instance,
                action,
                pressed: false,
                local,
            });
        }
    }

    fn logical_local(&mut self, scene: &Scene<'_>, instance: u32, point: Point) -> Option<Point> {
        let mut local = self
            .walk
            .local_point(&scene.tree, scene.root, instance, point)?;
        let t = scene.targets.get(instance as usize)?;
        if t.rtl && !t.mirrored_coordinates {
            local.x = scene.tree.nodes.get(instance as usize)?.frame.width - local.x;
        }
        Some(local)
    }

    fn yields(
        &mut self,
        scene: &Scene<'_>,
        instance: u32,
        point: Point,
        scroll_only: bool,
    ) -> bool {
        if !scene.targets[instance as usize].yields_to_controls {
            return false;
        }
        let within = |mut id: u32| {
            loop {
                if id == instance {
                    return true;
                }
                let Some(parent) = scene
                    .tree
                    .nodes
                    .get(id as usize)
                    .and_then(|n| n.parent)
                    .filter(|p| *p < id)
                else {
                    return false;
                };
                id = parent;
            }
        };
        self.hit(scene, point, |id, t| {
            within(id)
                || t.is_scroll_control
                || !scroll_only
                    && (t.control.interactive()
                        || t.on_press.is_some()
                        || t.control.kind == Kind::Field)
        })
        .is_some_and(|h| !within(h.instance))
    }

    fn set_focus(&mut self, next: Option<u32>) {
        if self.focus != next {
            self.focus = next;
            self.changes.push(Change::Focus(next));
        }
    }

    fn emit_hover(&mut self, scene: &Scene<'_>, id: u32, inside: bool, p: Option<Point>) -> bool {
        let Some(t) = scene.targets.get(id as usize) else {
            return false;
        };
        let Some(action) = t.on_hover else {
            return false;
        };
        let local = if t.hover_point {
            if let Some(p) = p {
                self.hover_point = p;
            }
            Some(self.hover_point)
        } else {
            None
        };
        self.changes.push(Change::Hover {
            instance: id,
            action,
            inside,
            local,
        });
        true
    }

    fn scrub_hover(&mut self, scene: &Scene<'_>, p: Point) {
        if scene.sliders.is_empty()
            || self
                .press
                .as_ref()
                .is_some_and(|p| matches!(p.tracking, Tracking::Slider(_)))
        {
            return;
        }
        let next = self
            .hit(scene, p, |_, t| t.scrub_hover && !t.control.disabled)
            .and_then(|h| {
                let index = scene
                    .sliders
                    .binary_search_by_key(&h.instance, |s| s.instance)
                    .ok()?;
                let slider = scene.sliders[index];
                let mut local = h.point;
                if scene.targets[h.instance as usize].control.mirrored {
                    local.x = scene.tree.nodes[h.instance as usize].frame.width - local.x;
                }
                Some((slider.scrubber, slider.hover_value(local)))
            });
        let find = |id| scene.sliders.iter().find(|s| s.scrubber.id == id);
        self.scrub.move_hover(
            next.map(|n| n.0),
            next.map(|n| n.1),
            |id| find(id).map(|s| s.scrubber),
            |change| {
                if let Some(slider) = find(change.id) {
                    self.changes.push(Change::Scrub {
                        instance: slider.instance,
                        action: change.action,
                        phase: super::tracking::Phase::Hover,
                        value: change.value,
                    });
                }
            },
        );
    }

    fn hover(&mut self, scene: &Scene<'_>, p: Point, leave: Option<Point>, content: bool) {
        self.scrub_hover(scene, p);
        let hit = self
            .hit(scene, p, |_, t| !t.control.disabled && t.on_hover.is_some())
            .filter(|h| !scene.targets[h.instance as usize].control.busy);
        let next = hit.map(|h| h.instance);
        if self.hover == next {
            if let Some(h) = hit
                && scene.targets[h.instance as usize].hover_point
                && (!content || h.point != self.hover_point)
            {
                self.emit_hover(scene, h.instance, true, Some(h.point));
            }
            return;
        }
        if let Some(old) = self.hover
            && self.emit_hover(scene, old, false, leave)
            && content
        {
            self.hover = None;
            self.changes.push(Change::SearchHoverAgain);
            return;
        }
        self.hover = next;
        if let Some(h) = hit {
            self.emit_hover(scene, h.instance, true, Some(h.point));
        }
    }
}

#[derive(Default)]
pub struct CapturedInstances {
    ids: [Option<crate::identity::InstanceId>; 9],
}

impl Controls {
    pub fn capture_instances(&self, instances: &[crate::session::Instance]) -> CapturedInstances {
        let (scroll, momentum) = self.scroll.indices();
        let active = [
            self.focus,
            self.hover,
            self.press.as_ref().map(|p| p.instance),
            self.drag.as_ref().map(|d| d.instance),
            self.press_handler.map(|p| p.0),
            scroll,
            momentum,
            self.pinches[0].instance,
            self.pinches[1].instance,
        ];
        CapturedInstances {
            ids: active.map(|id| {
                id.and_then(|i| instances.get(i as usize))
                    .map(|i| i.identity)
            }),
        }
    }

    pub fn rebind_instances(
        &mut self,
        captured: CapturedInstances,
        instances: &[crate::session::Instance],
    ) {
        let mut indices = [None; 9];
        let mut unresolved = captured.ids.iter().filter(|i| i.is_some()).count();
        if unresolved != 0 {
            for (index, instance) in instances.iter().enumerate() {
                for (i, id) in captured.ids.iter().enumerate() {
                    if *id == Some(instance.identity) && indices[i].is_none() {
                        indices[i] = u32::try_from(index).ok();
                        unresolved -= 1;
                    }
                }
                if unresolved == 0 {
                    break;
                }
            }
        }
        let [
            focus,
            hover,
            press,
            drag,
            handler,
            scroll,
            momentum,
            magnify,
            rotate,
        ] = indices;
        self.pinches[0].instance = magnify;
        self.pinches[1].instance = rotate;
        self.focus = focus;
        self.hover = hover;
        if let Some((p, id)) = self.press.as_mut().zip(press) {
            p.instance = id;
        } else {
            self.press = None;
        }
        if let Some((d, id)) = self.drag.as_mut().zip(drag) {
            d.instance = id;
        } else {
            self.drag = None;
        }
        self.press_handler = self
            .press_handler
            .zip(handler)
            .map(|((_, point), id)| (id, point));
        self.scroll.rebind(scroll, momentum);
    }
}

#[cfg(test)]
#[path = "pinch_tests.rs"]
mod pinch_tests;
