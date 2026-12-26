use super::*;
use loom_render::runtime::{Align, Rgba};

impl Bindings for Fixture {
    fn corners(&self, layer: &DisplayLayer) -> Result<([f32; 4], bool), Error> {
        let Command::Quad(i) = self.commands[layer.instance as usize] else {
            return Err(Error::Index);
        };
        let shape = self.quads[i as usize].shape;
        Ok((shape.radii, shape.smooth))
    }
    fn text(
        &self,
        layer: &DisplayLayer,
        _: Frame,
        _: Rgba,
        _: Align,
    ) -> Result<&[TextLine], Error> {
        let Command::Text(i) = self.commands[layer.instance as usize] else {
            return Err(Error::Index);
        };
        Ok(std::slice::from_ref(&self.text[i as usize]))
    }
    fn picture(&self, layer: &DisplayLayer, _: Frame) -> Result<Picture, Error> {
        let Command::Picture(i) = self.commands[layer.instance as usize] else {
            return Err(Error::Index);
        };
        Ok(self.pictures[i as usize])
    }
    fn vector(
        &self,
        layer: &DisplayLayer,
        _: Frame,
        id: u32,
        _: Rgba,
        _: Option<Rgba>,
    ) -> Result<DisplayList<'_>, Error> {
        let command = &self.commands[layer.instance as usize];
        assert!(matches!(*command,Command::Path(index) if index==id));
        Ok(DisplayList {
            commands: std::slice::from_ref(command),
            ..self.list()
        })
    }
}

pub(super) fn runtime(fixture: &Fixture) -> Display {
    let mut display = Display::default();
    let viewport = Frame {
        x: 0.,
        y: 0.,
        width: 96.,
        height: 72.,
    };
    let rgba = |color: u32| color.to_be_bytes().map(|c| f64::from(c) / 255.);
    for (index, &cmd) in fixture.commands.iter().enumerate() {
        let op = match cmd {
            Command::Quad(i) => {
                let q = fixture.quads[i as usize];
                let frame = q.shape.frame;
                let radius = f64::from(q.shape.radii[0]);
                if q.border > 0. {
                    assert_eq!(q.color, 0);
                    Op::Stroke {
                        frame,
                        color: rgba(q.border_color),
                        width: f64::from(q.border),
                        radius,
                    }
                } else if radius != 0. {
                    Op::Corners {
                        frame,
                        color: rgba(q.color),
                    }
                } else {
                    Op::Fill {
                        frame,
                        color: rgba(q.color),
                        radius,
                        ellipse: false,
                    }
                }
            }
            Command::Text(_) => Op::Text {
                frame: viewport,
                color: [1.; 4],
                align: Align::Start,
            },
            Command::Picture(i) => {
                let shape = fixture.pictures[i as usize].shape;
                Op::Picture {
                    frame: shape.frame,
                    radius: f64::from(shape.radii[0]),
                }
            }
            Command::Path(i) => Op::Vector {
                frame: viewport,
                picture: i,
                color: rgba(fixture.paths[i as usize].color),
                tint: None,
            },
            _ => panic!("unbound operation"),
        };
        display.layers.push(DisplayLayer {
            element: index as u32,
            instance: index as u32,
            frame: viewport,
            clip: viewport,
            opacity: 1.,
            ops: display.ops.len() as u32,
        });
        display.ops.push(op);
    }
    display
}

#[test]
fn runtime_clips_opacity_and_idle_revisions_match_command_tables() {
    let mut renderer = Presenter::default();
    let surface = Surface {
        width: 96.,
        height: 72.,
        scale: 2.,
        effects: false,
    };
    let mut revision = Revision {
        display: 0,
        resources: 1,
        session: 1,
    };
    let commands = Fixture::read(
        "clip 9 4 50 55 3\nopacity 0.625 2\nquad 0 0 50 62 0 ff0000ff 0 00000000\nquad 12 12 50 38 0 0000ffff 0 00000000",
    );
    assert_eq!(
        renderer.update(surface, revision, commands.list()),
        Ok(Damage::Full)
    );
    let mut display = Display::default();
    let frame = commands.quads[0].shape.frame;
    display.layers.push(DisplayLayer {
        element: 0,
        instance: 0,
        frame,
        clip: Frame {
            x: 9.,
            y: 4.,
            width: 50.,
            height: 55.,
        },
        opacity: 0.625,
        ops: 0,
    });
    for quad in &commands.quads {
        display.ops.push(Op::Fill {
            frame: quad.shape.frame,
            color: quad.color.to_be_bytes().map(|c| f64::from(c) / 255.),
            radius: 0.,
            ellipse: false,
        });
    }
    revision.display += 1;
    assert_eq!(
        renderer.update(surface, revision, &display),
        Ok(Damage::None)
    );
    display.layers[0].ops = 999;
    assert_eq!(
        renderer.update(surface, revision, &display),
        Ok(Damage::None)
    );
    revision.display += 1;
    assert_eq!(
        renderer.update(surface, revision, &display),
        Err(Error::Index)
    );
    display.layers[0].ops = 0;
    display.ops.push(Op::Picture { frame, radius: 4. });
    assert_eq!(
        renderer.update(surface, revision, &display),
        Err(Error::Resource)
    );
}

#[test]
fn retained_plain_boxes_use_less_than_a_quarter_of_the_item_storage() {
    use super::super::super as host;
    let mut bridge = Stage::default();
    let surface = Surface {
        width: 96.,
        height: 72.,
        scale: 1.,
        effects: false,
    };
    let mut display = Display::default();
    let clip = Frame {
        x: 0.,
        y: 0.,
        width: 96.,
        height: 72.,
    };
    host::swap(&mut bridge);
    host::begin(rect(0., 0., 96., 72.), 1.);
    for i in 0u32..4096 {
        let frame = Frame {
            x: f64::from(i % 92) + 0.25,
            y: f64::from(i / 92) + 0.5,
            width: 3.5,
            height: 2.25,
        };
        let color = i.wrapping_mul(2654435761) | 255;
        let [x, y, w, h] = placement(frame);
        host::loom_quad(x, y, w, h, 0., 0., 0., 0., color, 0., 0);
        display.layers.push(DisplayLayer {
            element: i,
            instance: i,
            frame,
            clip,
            opacity: 1.,
            ops: i,
        });
        display.ops.push(Op::Fill {
            frame,
            color: color.to_be_bytes().map(|v| f64::from(v) / 255.),
            radius: 0.,
            ellipse: false,
        });
    }
    let baseline = host::end();
    host::swap(&mut bridge);
    let mut presenter = Presenter::default();
    presenter
        .update(
            surface,
            Revision {
                session: 1,
                display: 1,
                resources: 1,
            },
            &display,
        )
        .unwrap();
    let old = baseline.frame.as_ref().unwrap();
    let new = presenter.scene.as_ref().unwrap().frame.as_ref().unwrap();
    assert_eq!(old.items.len(), 4096);
    assert_eq!(new.items.len(), 1);
    let Shape::Specks(packed) = &new.items[0].shape else {
        panic!()
    };
    assert_eq!(packed.len(), 4096);
    let old_bytes = old.items.capacity() * std::mem::size_of::<Item>();
    let new_bytes =
        new.items.capacity() * std::mem::size_of::<Item>() + std::mem::size_of_val(packed.as_ref());
    println!("retained items bytes, bridge {old_bytes}, runtime {new_bytes}");
    assert!(new_bytes * 4 < old_bytes);
}

#[test]
fn dense_batches_only_damage_the_changed_run() {
    let mut fixture = Fixture::read(&"quad 1 1 3 3 0 ff0000ff 0 00000000\n".repeat(64));
    fixture.quads[30].shape.frame = Frame {
        x: 10.,
        y: 11.,
        width: 4.,
        height: 3.,
    };
    let surface = Surface {
        width: 40.,
        height: 40.,
        scale: 2.,
        effects: false,
    };
    let mut presenter = Presenter::default();
    let mut update = |display, fixture: &Fixture| {
        presenter
            .update(
                surface,
                Revision {
                    session: 1,
                    resources: 1,
                    display,
                },
                &runtime(fixture),
            )
            .unwrap()
    };
    assert_eq!(update(1, &fixture), Damage::Full);
    assert_eq!(update(2, &fixture), Damage::None);
    fixture.quads[30].shape.frame.x = 20.;
    assert_eq!(
        update(3, &fixture),
        Damage::Pixels {
            left: 19,
            top: 21,
            right: 49,
            bottom: 29
        }
    );
    fixture.commands.remove(30);
    assert_eq!(
        update(4, &fixture),
        Damage::Pixels {
            left: 39,
            top: 21,
            right: 49,
            bottom: 29
        }
    );
    fixture.commands.insert(30, Command::Quad(30));
    assert_eq!(
        update(5, &fixture),
        Damage::Pixels {
            left: 39,
            top: 21,
            right: 49,
            bottom: 29
        }
    );
}

#[test]
fn flat_instance_tables_match_all_six_operations() {
    use loom_render::bindings::{Content, Instance, Prepared};
    let _guard = media::tests::exclusive();
    let mut window = Capture::open(96., 72., 1.5).unwrap();
    let mut fixture = Fixture::read_at(RUNTIME, 1.5);
    fixture.prepare_resources().unwrap();
    let clip = [fixture.quads[1].shape];
    let mut instances = [Instance::default(); 7];
    instances[1].content = Content::Text(TableRange { start: 0, count: 1 });
    instances[2].content = Content::Picture(0);
    instances[3].content = Content::Picture(1);
    instances[4].corners = Some(0);
    instances[6].content = Content::Vector {
        picture: 0,
        drawing: 0,
    };
    let drawings = [DisplayList {
        commands: &fixture.commands[6..],
        ..fixture.list()
    }];
    let prepared = Prepared {
        instances: &instances,
        corners: &clip,
        lines: &fixture.text,
        pictures: &fixture.pictures,
        drawings: &drawings,
        ..Default::default()
    };
    let display = fixture.runtime.as_ref().unwrap();
    let revision = Revision {
        session: 7,
        display: 1,
        resources: 2,
    };
    let image = window
        .render(
            revision,
            RuntimeFrame {
                display,
                resources: &prepared,
            },
        )
        .unwrap()
        .unwrap();
    let mut reference = Capture::open(96., 72., 1.5).unwrap();
    let direct = reference.render(revision, fixture.list()).unwrap().unwrap();
    assert_eq!(image, direct);
    assert!(
        window
            .render(
                revision,
                RuntimeFrame {
                    display,
                    resources: &prepared
                }
            )
            .unwrap()
            .is_none()
    );
    let empty = Prepared {
        drawings: &[],
        ..prepared
    };
    assert!(matches!(
        window.render(
            Revision {
                resources: 3,
                ..revision
            },
            RuntimeFrame {
                display,
                resources: &empty
            }
        ),
        Err(Error::Index)
    ));
    assert_eq!(window.expose().unwrap(), image);
}
