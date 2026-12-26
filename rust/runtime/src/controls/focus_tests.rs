use super::{
    Point,
    batch::{Change, Controls, Input, Scene, Target, TimedInput},
    focus::*,
    hit::{HitEdge, HitNode, HitTree},
    widgets::Kind,
};
use crate::model::{ActionId, Frame, TableRange};

#[test]
fn preview_and_disabled_fields_keep_focus() {
    assert_eq!(request(Some(1), false, false), Request::Focus(1));
    assert_eq!(request(Some(1), true, false), Request::Ignore);
    assert_eq!(request(Some(1), false, true), Request::Ignore);
    assert_eq!(request(None, false, false), Request::Clear);
    assert_eq!(request(None, true, false), Request::Clear);
    let mut fixture = Fixture::default();
    let mut scene = fixture.scene();
    scene.targets[1].control.kind = Kind::Field;
    scene.targets[1].control.disabled = true;
    scene.targets[2].control.kind = Kind::Button;
    scene.targets[2].control.disabled = true;
    let mut c = Controls::default();
    let events = [2, 1, 2].map(|id| TimedInput {
        time: 0.,
        event: Input::Focus(Some(id)),
    });
    assert_eq!(c.batch(&mut scene, &events), [Change::Focus(Some(2))]);
}

#[test]
fn input_control_answers_before_text_or_view() {
    use FieldKind::*;
    let answer = |kind: FieldKind, control, field| {
        let r = kind.responder(|| control, || field);
        let name = match r {
            Responder::Control(n) | Responder::Field(n) => n,
            Responder::View => "view",
        };
        (name, r.keeps_ring())
    };
    assert_eq!(
        answer(Text, Some("control"), Some("text")),
        ("control", false)
    );
    assert_eq!(answer(Text, None, Some("text")), ("text", true));
    assert_eq!(answer(Text, None, None), ("view", true));
    assert_eq!(
        answer(Input, Some("control"), Some("text")),
        ("control", false)
    );
    assert_eq!(answer(Input, None, Some("text")), ("view", true));
    assert_eq!(answer(Other, Some("control"), Some("text")), ("view", true));
}

#[test]
fn responder_is_held_by_input_or_view() {
    use FieldKind::*;
    assert!(Text.holds(1, Some(1), false));
    assert!(!Text.holds(1, Some(2), true));
    assert!(!Text.holds(1, None, true));
    assert!(Other.holds(1, None, true));
    assert!(!Other.holds(1, Some(1), false));
}

#[test]
fn without_window_the_focused_field_is_the_input() {
    let field = Some((1, FieldKind::Text));
    assert_eq!(input(false, None, field), Some(1));
    assert_eq!(input(false, Some(1), Some((2, FieldKind::Other))), None);
    assert_eq!(input(false, Some(1), None), None);
    assert_eq!(input(true, None, field), None);
    assert_eq!(input(true, Some(1), None), Some(1));
}

#[test]
fn focused_field_published_once_per_change() {
    assert_eq!(published(Some("name"), ""), Some("name"));
    assert_eq!(published(Some("name"), "name"), None);
    assert_eq!(published(None, "name"), Some(""));
    assert_eq!(published(None, ""), None);
    assert_eq!(published(Some(""), ""), None);
}

struct Fixture {
    nodes: [HitNode; 4],
    edges: [HitEdge; 3],
    targets: [Target; 4],
    controls: Controls,
}

impl Default for Fixture {
    fn default() -> Self {
        let mut nodes = [HitNode::default(); 4];
        let mut targets = [Target::default(); 4];
        nodes[0].frame = Frame {
            x: 0.,
            y: 0.,
            width: 120.,
            height: 30.,
        };
        nodes[0].children = TableRange { start: 0, count: 3 };
        for i in 1..=3 {
            nodes[i].parent = Some(0);
            nodes[i].frame = Frame {
                x: i as f64 * 30.,
                y: 0.,
                width: 30.,
                height: 30.,
            };
            targets[i].on_hover = Some(ActionId(i as u32));
            targets[i].hover_point = i != 3;
        }
        Self {
            nodes,
            edges: [1, 2, 3].map(|child| HitEdge {
                child,
                pinned_shift: None,
            }),
            targets,
            controls: Controls::default(),
        }
    }
}

impl Fixture {
    fn scene(&mut self) -> Scene<'_> {
        Scene {
            targets: &mut self.targets,
            sliders: &mut [],
            scale: 1.,
            focus_order: &[],
            root: 0,
            tree: HitTree {
                nodes: &mut self.nodes,
                edges: &self.edges,
                poses: &[],
                lazy: &[],
                offsets: &[],
                grid_starts: &[],
                row_edges: &[],
                content_poses: &[],
            },
        }
    }

    fn events(&mut self, events: &[(u32, i32, i32, bool)], leave: bool) -> Vec<String> {
        let mut c = std::mem::take(&mut self.controls);
        let mut scene = self.scene();
        let mut result = Vec::new();
        for &(id, x, y, content_changed) in events {
            let event = Input::Hover {
                point: Point {
                    x: (id * 30) as f64 + x as f64,
                    y: y as f64,
                },
                leave_local: leave.then_some(Point { x: -1., y: -2. }),
                content_changed,
            };
            for change in c.batch(&mut scene, &[TimedInput { event, time: 0. }]) {
                match change {
                    Change::Hover {
                        instance,
                        inside,
                        local,
                        ..
                    } => {
                        let mut text = format!(
                            "{} {}",
                            ["", "a", "b", "plain"][*instance as usize],
                            if *inside { "in" } else { "out" }
                        );
                        if let Some(p) = local {
                            text += &format!(" {} {}", p.x, p.y);
                        }
                        result.push(text);
                    }
                    Change::SearchHoverAgain => (),
                    _ => panic!(),
                }
            }
        }
        self.controls = c;
        result
    }
}

#[test]
fn old_view_before_new_on_move() {
    let mut f = Fixture::default();
    assert_eq!(
        f.events(
            &[
                (1, 1, 2, false),
                (1, 1, 2, false),
                (2, 3, 4, false),
                (3, 5, 6, false),
                (3, 7, 8, false),
                (0, 0, 0, false),
                (0, 0, 0, false)
            ],
            true
        ),
        [
            "a in 1 2",
            "a in 1 2",
            "a out -1 -2",
            "b in 3 4",
            "b out -1 -2",
            "plain in",
            "plain out"
        ]
    );
    assert_eq!(f.controls.hovered(), None);
    assert!(!f.controls.needs_hover_search());
}

#[test]
fn missing_leave_location_uses_last_point() {
    let mut f = Fixture::default();
    assert_eq!(
        f.events(&[(1, 1, 2, false), (0, 0, 0, false)], false),
        ["a in 1 2", "a out 1 2"]
    );
}

#[test]
fn moved_content_does_not_repeat_stationary_coordinates() {
    let mut f = Fixture::default();
    assert_eq!(
        f.events(&[(1, 1, 2, true), (1, 1, 2, true), (1, 1, 3, true)], true),
        ["a in 1 2", "a in 1 3"]
    );
}

#[test]
fn content_searches_again_after_leave() {
    let mut f = Fixture::default();
    assert_eq!(
        f.events(&[(1, 1, 2, false), (2, 3, 4, true)], true),
        ["a in 1 2", "a out -1 -2"]
    );
    assert!(f.controls.needs_hover_search());
    assert_eq!(f.events(&[(3, 0, 0, true)], true), ["plain in"]);
    assert_eq!(f.controls.hovered(), Some(3));
}

#[test]
fn reaction_finding_view_supersedes_search() {
    let mut f = Fixture::default();
    assert_eq!(
        f.events(&[(1, 1, 2, false), (3, 0, 0, true), (2, 9, 9, true)], true),
        ["a in 1 2", "a out -1 -2", "b in 9 9"]
    );
    assert!(!f.controls.needs_hover_search());
}

#[test]
fn detached_views_release_hover() {
    let mut f = Fixture::default();
    f.events(&[(1, 1, 2, false)], true);
    let mut c = std::mem::take(&mut f.controls);
    assert_eq!(c.hovered(), Some(1));
    c.batch(
        &mut f.scene(),
        &[TimedInput {
            time: 1.,
            event: Input::Detached(1),
        }],
    );
    assert_eq!(c.hovered(), None);
}

#[test]
fn ring_uses_drawn_frames() {
    let mut f = Fixture::default();
    f.targets[0].scroll = Some(super::scroll::ScrollPosition {
        value: 0.,
        viewport: 30.,
        page_length: 6.,
        horizontal: false,
        furthest: 200.,
        sticks_to_bottom: false,
    });
    let scene = f.scene();
    let moved = |i| {
        let mut rect = scene.focus_frame(i)?;
        rect.x += 10.;
        rect.y += 30.;
        Some(rect)
    };
    let ring = scene.ring(1, 3., moved).unwrap();
    assert_eq!(
        ring.frame,
        Frame {
            x: 37.,
            y: 27.,
            width: 36.,
            height: 36.
        }
    );
    assert_eq!(ring.radius, 6.);
    assert_eq!(
        scene.ring(1, 3., |i| {
            let mut rect = moved(i)?;
            if i == 1 {
                rect.y += 500.;
            }
            Some(rect)
        }),
        None
    );
}

#[test]
fn hover_color_and_handler_choose_their_own_targets() {
    let mut fixture = Fixture::default();
    let mut controls = Controls::default();
    let mut scene = fixture.scene();
    scene.targets[0].hover_color = true;
    let event = TimedInput {
        time: 1.,
        event: Input::Hover {
            point: Point { x: 31., y: 1. },
            leave_local: None,
            content_changed: false,
        },
    };
    assert!(
        controls
            .batch(&mut scene, &[event])
            .contains(&Change::HoverColor(Some(0)))
    );
    assert_eq!(controls.hovered(), Some(1));
    assert!(
        !controls
            .batch(&mut scene, &[event])
            .iter()
            .any(|c| matches!(c, Change::HoverColor(_)))
    );
    scene.targets[1].hover_color = true;
    scene.targets[1].control.busy = true;
    assert!(
        controls
            .batch(&mut scene, &[event])
            .contains(&Change::HoverColor(None))
    );
    scene.targets[1].control.busy = false;
    scene.targets[1].control.disabled = true;
    assert!(
        controls
            .batch(&mut scene, &[event])
            .contains(&Change::HoverColor(Some(0)))
    );
    scene.targets[1].control.disabled = false;
    assert!(
        controls
            .batch(&mut scene, &[event])
            .contains(&Change::HoverColor(Some(1)))
    );
    assert!(
        controls
            .batch(
                &mut scene,
                &[TimedInput {
                    time: 2.,
                    event: Input::Detached(1)
                }]
            )
            .contains(&Change::HoverColor(None))
    );
}

#[test]
fn wheel_on_child_moves_nearest_area_then_parent_in_the_same_turn() {
    use super::{scroll::ScrollPosition, wheel::Phase};
    use crate::identity::InstanceId;
    let mut f = Fixture::default();
    let mut c = Controls::default();
    let mut scene = f.scene();
    let state = ScrollPosition {
        value: 10.,
        horizontal: false,
        furthest: 500.,
        viewport: 30.,
        page_length: 6.,
        sticks_to_bottom: false,
    };
    scene.targets[0].scroll = Some(state);
    scene.targets[1].scroll = Some(ScrollPosition {
        value: 80.,
        furthest: 100.,
        ..state
    });
    scene.targets[1].identity = InstanceId(1);
    let wheel = |point: Point, dy, precise| Input::Wheel {
        point,
        dx: 0.,
        dy,
        precise,
        phase: Phase::None,
        momentum: Phase::None,
        modifiers: 0,
        inverted: false,
    };
    let event = wheel(Point { x: 31., y: 1. }, -50., true);
    assert_eq!(
        c.batch(&mut scene, &[TimedInput { time: 1., event }]),
        [
            Change::Scroll {
                instance: 1,
                offset: 100.,
                sticks_to_bottom: true
            },
            Change::Scroll {
                instance: 0,
                offset: 40.,
                sticks_to_bottom: false
            }
        ]
    );
    assert_eq!(scene.tree.nodes[0].scroll_offset.unwrap().y, 40.);
    assert_eq!(scene.tree.nodes[1].scroll_offset.unwrap().y, 100.);
    let coarse = wheel(Point { x: 5., y: 5. }, 1., false);
    assert_eq!(
        c.batch(
            &mut scene,
            &[TimedInput {
                time: 2.,
                event: coarse
            }]
        ),
        [Change::Scroll {
            instance: 0,
            offset: 0.,
            sticks_to_bottom: false
        }]
    );
    scene.targets[0].swallows_in_tree = true;
    scene.targets[0].swallows_scroll = true;
    assert_eq!(
        c.batch(&mut scene, &[TimedInput { time: 3., event }]),
        [Change::Consumed]
    );
}
