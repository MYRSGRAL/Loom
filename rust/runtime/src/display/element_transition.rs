use super::{Grid, Stage, motion::FRAME};
use crate::{
    hashing::Map,
    identity::InstanceId,
    layout::{
        box_model::Size,
        page::PageLayout,
        tree::{Kind, NIL, bit},
    },
};
use loom_motion::{
    Rect,
    element_transition::{Context, Moving, Pose, Side, sides},
};

#[derive(Default)]
pub(crate) struct Entrances {
    screen: Option<(InstanceId, Size, Grid)>,
    pending: Map<u32, Box<str>>,
    time: f64,
    active: Map<u32, Moving>,
}

impl Entrances {
    pub(crate) fn observes(&self) -> bool {
        self.screen.is_some()
    }

    pub(crate) fn inserted(&mut self, e: u32, text: &str) {
        let side = sides(text).0;
        if !side.is_empty() && side != "none" {
            self.pending.insert(e, side.into());
        }
    }

    pub(crate) fn forget(&mut self, e: u32) {
        self.active.remove(&e);
        self.pending.remove(&e);
    }

    pub(crate) fn pose(&self, e: u32) -> Option<Pose> {
        self.active.get(&e).map(|moving| moving.pose(self.time))
    }

    pub(crate) fn active(&self) -> bool {
        !self.active.is_empty()
    }
}

impl PageLayout {
    pub(crate) fn begin_entrances(&mut self, stage: Option<Stage>, size: Size, grid: Grid, wake: &mut Option<f64>) {
        let root = self.root();
        let screen = stage.filter(|_| root != NIL).map(|_| (self.identity(root), size, grid));
        if screen != self.entrances.screen || stage.is_none_or(|s| s.reduces_motion) {
            self.entrances.pending.clear();
            self.entrances.active.clear();
            self.entrances.screen = screen;
            return;
        }
        let Some(stage) = stage else { return };
        self.entrances.time = stage.time;
        self.entrances.active.retain(|_, moving| moving.moves(stage.time));
        for (e, text) in self.entrances.pending.drain() {
            let tree = &self.layout.tree;
            let node = tree.n(e);
            if node.kind.transparent() {
                continue;
            }
            let mut id = e;
            let mut shown = true;
            while id != NIL {
                let n = tree.n(id);
                let parent = n.parent;
                if tree.style(id).has(crate::layout::style::flag::HIDDEN)
                    || parent != NIL
                        && (matches!(tree.n(parent).kind, Kind::List | Kind::HList)
                            || tree.n(parent).kind == Kind::Fits && tree.chosen(parent) != id)
                {
                    shown = false;
                    break;
                }
                id = parent;
            }
            if !shown {
                continue;
            }
            let f = node.frame;
            let motions = self.effects.get(&e).and_then(|effects| effects.motions.as_ref());
            let context = Context {
                frame: Rect::new(f.x, f.y, f.width, f.height),
                container_width: tree.host(e).map(|host| tree.n(host).frame.width),
                mirrored: node.has(bit::MIRRORED),
                own: motions.and_then(|m| m.curve),
                animation: motions.map_or(0., |m| m.duration),
                update_duration: 0.,
                blur_limit: self.limits.blur,
            };
            let moving = Moving::entering(Side::read(&text, crate::number::parse_double), context, stage.time);
            if moving.moves(stage.time) {
                self.entrances.active.insert(e, moving);
            }
        }
        if self.entrances.active() {
            *wake = Some(FRAME);
        }
    }
}
