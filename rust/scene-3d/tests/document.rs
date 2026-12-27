#![forbid(unsafe_code)]
use loom_compiler::{Options, libraries::Libraries};
use loom_runtime::{
    binary::DecodeProfile,
    document::decode,
    model::SlotId,
    session::{Event, Input, Session},
};
use loom_scene_3d::{DocumentScene, NoPhysics, Rest, Trust};

fn compile(source: &str) -> Vec<u8> {
    let libs = Libraries::standard();
    let opts = Options {
        trust: loom_compiler::Trust::App,
        prelude: None,
        libraries: &libs,
        resolver: None,
        source_id: None,
        lints: false,
        pixels: false,
    };
    loom_compiler::compile(source, &opts)
        .unwrap()
        .document
        .encoded()
        .unwrap()
}
#[test]
fn compiled_scene_retains_handles_moves_one_mesh_and_hides_its_group() {
    let document = compile(include_str!("fixtures/room.loom"));
    let mut session = Session::open(
        decode(&document, DecodeProfile::Bundled).unwrap(),
        loom_runtime::model::Trust::App,
    )
    .unwrap();
    let root = session
        .instances()
        .iter()
        .position(|e| e.kind == 24)
        .unwrap();
    let mut scene = DocumentScene::new(Trust::App);
    let frame = scene
        .frame_session(&session, 1, root, 0., [64.; 2], &mut NoPhysics, &mut Rest)
        .unwrap();
    assert_eq!(frame.snapshot.added.len(), 3);
    assert_eq!(frame.picture.instances.len(), 2);
    assert_eq!(frame.picture.view.eye, [0., 5., 5.]);
    assert_eq!(frame.picture.view.background, 0xff563412);
    assert!(frame.light.projection.is_none());
    let cube = frame.snapshot.added[1];
    assert_eq!(frame.snapshot.get(cube).unwrap().world[3], [1., 2., 0., 1.]);
    assert_eq!(frame.picture.instances[0].color, 0xff0000ff);
    session
        .step(&[Event::Set(SlotId(0), Input::Int(5))])
        .unwrap();
    let frame = scene
        .frame_session(&session, 1, root, 0., [64.; 2], &mut NoPhysics, &mut Rest)
        .unwrap();
    assert_eq!(frame.snapshot.get(cube).unwrap().world[3], [5., 2., 0., 1.]);
    assert!(frame.snapshot.added.is_empty());
    let frame = scene
        .frame_session(&session, 1, root, 0., [64.; 2], &mut NoPhysics, &mut Rest)
        .unwrap();
    assert!(frame.snapshot.changed.is_empty());
    session
        .step(&[Event::Set(SlotId(1), Input::Bool(false))])
        .unwrap();
    let frame = scene
        .frame_session(&session, 1, root, 0., [64.; 2], &mut NoPhysics, &mut Rest)
        .unwrap();
    assert!(frame.picture.instances.is_empty());
    assert!(frame.snapshot.get(cube).unwrap().bounds.is_none());
}

#[test]
#[allow(non_snake_case)]
fn testContainersDiscoveryKeepsPrimaryHandlesRootAndEnforcesCap() {
    let bytes = compile(
        r#"state before = false
VStack {
    if before { Scene3D(shadows: false) { Mesh(.box).id("first") } }
    for i in [0, 1, 2, 3, 4] key i { Scene3D(shadows: false) { Mesh(.box) } }
}"#,
    );
    let mut session = Session::open(
        decode(&bytes, DecodeProfile::Bundled).unwrap(),
        loom_runtime::model::Trust::App,
    )
    .unwrap();
    let initial = DocumentScene::containers(&session, 0, None, 4);
    assert_eq!(initial.len(), 4);
    let primary = session.instances()[initial[0]].identity.0;
    assert_eq!(
        DocumentScene::containers(&session, initial[0], None, 4),
        [initial[0]]
    );
    session
        .step(&[Event::Set(SlotId(0), Input::Bool(true))])
        .unwrap();
    let kept = DocumentScene::containers(&session, 0, Some(primary), 4);
    assert_eq!(kept.len(), 4);
    assert_eq!(session.instances()[kept[0]].identity.0, primary);
    assert_eq!(
        DocumentScene::containers(&session, 0, Some(primary), 1).len(),
        1
    );
    assert!(!DocumentScene::holds_panels(session.document()));
    let bare = compile("Scene3D { Rect() }");
    let bare = Session::open(
        decode(&bare, DecodeProfile::Bundled).unwrap(),
        loom_runtime::model::Trust::App,
    )
    .unwrap();
    assert!(DocumentScene::containers(&bare, 0, None, 4).is_empty());
    let panel = compile("Scene3D(shadows: false) { Panel3D(.texture, width: 2) { Rect() } }");
    assert!(DocumentScene::holds_panels(
        &decode(&panel, DecodeProfile::Bundled).unwrap()
    ));
}

#[test]
fn voxel_instances_share_compiled_geometry_and_drop_with_their_group() {
    let bytes = compile(
        r####"voxels crate(palette: ["w": "#c8874a", "d": "#8a5a2e"], size: [2, 2, 2], data: """
wd wd
dd ww
""", scale: 0.5)
state shown = true
Scene3D(shadows: false) {
    if shown { Voxels("crate")
        Voxels("crate").position([1,0,0]) }
}"####,
    );
    let mut session = Session::open(
        decode(&bytes, DecodeProfile::Bundled).unwrap(),
        loom_runtime::model::Trust::App,
    )
    .unwrap();
    let mut scene = DocumentScene::new(Trust::App);
    let root = DocumentScene::containers(&session, 0, None, 4)[0];
    let f = scene
        .frame_session(&session, 1, root, 0., [64.; 2], &mut NoPhysics, &mut Rest)
        .unwrap();
    assert_eq!(f.picture.instances.len(), 2);
    let mesh = &f.picture.instances[0].mesh;
    assert!(!mesh.indices().is_empty());
    assert!(std::ptr::eq(
        mesh.vertices(),
        f.picture.instances[1].mesh.vertices()
    ));
    session
        .step(&[Event::Set(SlotId(0), Input::Bool(false))])
        .unwrap();
    let f = scene
        .frame_session(&session, 1, root, 0., [64.; 2], &mut NoPhysics, &mut Rest)
        .unwrap();
    assert!(f.picture.instances.is_empty());
}

fn emitter_stage(nodes: &str, trust: Trust) -> (Vec<u8>, DocumentScene) {
    let source = format!(
        r##"Scene3D(camera: .ortho(size: 4, position: [0, 0, 10], target: [0, 0, 0]), background: "#0000ff", shadows: false) {{
        {nodes}
    }}.frame(width: 96, height: 96)"##
    );
    (compile(&source), DocumentScene::new(trust))
}

#[test]
#[allow(non_snake_case)]
fn testClippedParticlesLeaveRoomForVisibleOnes() {
    let (bytes, mut scene) = emitter_stage(
        r#"Emitter3D(image: "spark", rate: 20, life: 3, velocity: 0, size: 0.5, warmUp: 0.6).position([100, 0, 0])
        Emitter3D(image: "spark", rate: 2, life: 3, velocity: 0, size: 0.5, warmUp: 0.6)"#,
        Trust::App,
    );
    let session = Session::open(
        decode(&bytes, DecodeProfile::Bundled).unwrap(),
        loom_runtime::model::Trust::App,
    )
    .unwrap();
    let root = DocumentScene::containers(&session, 0, None, 4)[0];
    scene.driver.texture(
        "spark",
        Some(&loom_raster_3d::Texture::new(1, 1, vec![255, 0, 0, 255]).unwrap()),
    );
    let frame = scene
        .frame_session(&session, 1, root, 0., [96.; 2], &mut NoPhysics, &mut Rest)
        .unwrap();
    let mut renderer = loom_raster_3d::Renderer::default();
    let pixels = renderer.draw(frame.picture, 96, 96).unwrap().pixels;
    let center = (48 * 96 + 48) * 4;
    assert_eq!(&pixels[center..center + 4], &[255, 0, 0, 255]);
}

#[test]
#[allow(non_snake_case)]
fn testOnlyAppScenesAskTheHostForPictures() {
    for (trust, rt) in [
        (Trust::User, loom_runtime::model::Trust::User),
        (Trust::Untrusted, loom_runtime::model::Trust::Untrusted),
    ] {
        let (bytes, mut scene) = emitter_stage(
            r#"Emitter3D(image: "spark", rate: 2, life: 3, velocity: 0, size: 0.5, warmUp: 0.6)"#,
            trust,
        );
        let session = Session::open_restricted(&bytes, rt, &[], &[]).unwrap();
        let root = DocumentScene::containers(&session, 0, None, 4)[0];
        scene.driver.texture(
            "spark",
            Some(&loom_raster_3d::Texture::new(1, 1, vec![255, 0, 0, 255]).unwrap()),
        );
        let frame = scene
            .frame_session(&session, 1, root, 0., [96.; 2], &mut NoPhysics, &mut Rest)
            .unwrap();
        assert!(!frame.lively);
        assert!(frame.picture.detail.emitters.is_empty());
        let mut renderer = loom_raster_3d::Renderer::default();
        let pixels = renderer.draw(frame.picture, 96, 96).unwrap().pixels;
        let center = (48 * 96 + 48) * 4;
        assert_eq!(&pixels[center..center + 4], &[0, 0, 255, 255]);
    }
}

#[test]
fn compiled_game_queries_follow_the_authored_navigation_grid() {
    use loom_scene_3d::{GameAnswer, GridAnswer};
    let bytes = compile(
        r#"state grid = "farm"
state start = [-8, -8]
state end = [-2,8]
state radius = 0.3
state layout = [[0,0,12,1], [6,6,1.5]]
Scene3D(camera: .ortho) {
    NavGrid("farm", origin: [-10,-10], size: [20,20], cell: 0.5, blocked: layout, open: [[0,0,1.6,3]])
}"#,
    );
    let mut session =
        Session::open_restricted(&bytes, loom_runtime::model::Trust::Untrusted, &[], &[]).unwrap();
    let mut scene = DocumentScene::new(Trust::Untrusted);
    let root = DocumentScene::containers(&session, 0, None, 4)[0];
    for attempt in 0..2 {
        scene
            .frame_session(&session, 1, root, 0., [96.; 2], &mut NoPhysics, &mut Rest)
            .unwrap();
        let args = &session.state()[..4];
        let Some(GameAnswer::Grid(GridAnswer::Path(route))) =
            scene.query(&session, 1, "g3d.path", args, 0.)
        else {
            panic!("missing route")
        };
        assert_eq!(route.first(), Some(&[-8., -8.]));
        assert_eq!(route.last(), Some(&[-2., 8.]));
        assert_eq!(
            scene.query(&session, 1, "g3d.reachable", args, 0.),
            Some(GameAnswer::Grid(GridAnswer::Reachable(true)))
        );
        assert_eq!(
            scene.query(
                &session,
                1,
                "g3d.nearestFree",
                &[args[0], args[2], args[3]],
                0.
            ),
            Some(GameAnswer::Grid(GridAnswer::NearestFree([-2., 8.])))
        );
        assert_eq!(scene.query(&session, 1, "g3d.height", &[], 0.), None);
        if attempt == 0 {
            session
                .step(&[Event::Set(
                    SlotId(4),
                    Input::List(&[Input::List(&[
                        Input::Int(0),
                        Input::Int(0),
                        Input::Int(20),
                        Input::Int(1),
                    ])]),
                )])
                .unwrap();
        }
    }
    let count = (0..200)
        .filter(|_| {
            scene
                .query(&session, 1, "g3d.reachable", &session.state()[..3], 10.)
                .is_some()
        })
        .count();
    assert!((1..=120).contains(&count));
}

#[test]
fn navigation_mesh_tracks_the_authored_bridge() {
    use loom_runtime::model::Value;
    use loom_scene_3d::GameAnswer;
    let bytes = compile(
        r#"state gap = 0
Scene3D(camera: .ortho) {
    Mesh(.box).size([6,1,6]).position([0,-0.5,0]).navmesh()
    Mesh(.box).size([2,1,6]).position([4,-0.5-gap,0]).navmesh()
    Mesh(.box).size([6,1,6]).position([8,-0.5,0]).navmesh()
}"#,
    );
    let mut session = Session::open(
        decode(&bytes, DecodeProfile::Bundled).unwrap(),
        loom_runtime::model::Trust::App,
    )
    .unwrap();
    let mut scene = DocumentScene::new(Trust::App);
    let root = DocumentScene::containers(&session, 0, None, 4)[0];
    let args = [0, 0, 0, 9, 0, 2].map(Value::Int);
    scene
        .frame_session(&session, 1, root, 0., [96.; 2], &mut NoPhysics, &mut Rest)
        .unwrap();
    let Some(GameAnswer::Path(route)) = scene.query(&session, 1, "g3d.navPath", &args, 0.) else {
        panic!("missing bridge")
    };
    assert_eq!(route.last(), Some(&[9., 0., 2.]));
    assert_eq!(
        scene.query(&session, 1, "g3d.navNearest", &args[3..], 0.),
        Some(GameAnswer::Point([9., 0., 2.]))
    );
    session
        .step(&[Event::Set(SlotId(0), Input::Int(5))])
        .unwrap();
    scene
        .frame_session(&session, 1, root, 0., [96.; 2], &mut NoPhysics, &mut Rest)
        .unwrap();
    assert_eq!(scene.query(&session, 1, "g3d.navPath", &args, 0.), None);
}

fn render_panel(nodes: &str, width: usize, pixels: Vec<u8>) -> Vec<u8> {
    use loom_runtime::{
        access::AccessHost,
        layout::{
            box_model::Size,
            engine::TextAnswer,
            page::{TextHost, TextItem},
        },
        page::{Page, Surface},
    };
    struct Host;
    impl AccessHost for Host {}
    impl TextHost for Host {
        fn text(&mut self, _: TextItem<'_>, _: f64) -> TextAnswer {
            TextAnswer {
                size: Size::default(),
                reusable: true,
            }
        }
        fn image(&mut self, _: &str) -> Size {
            Size::default()
        }
    }
    let bytes = compile(&format!(
        r##"Scene3D(camera: .ortho(size: 4,position:[0,0,10],target:[0,0,0]),background:"#000000") {{
        {nodes}
        Panel3D(.texture, width:2) {{ Rect() }}.frame(width:100,height:100).material(.unlit)
    }}.frame(width:100,height:100)"##
    ));
    let session = Session::open(
        decode(&bytes, DecodeProfile::Bundled).unwrap(),
        loom_runtime::model::Trust::App,
    )
    .unwrap();
    let root = DocumentScene::containers(&session, 0, None, 4)[0];
    let page = Page::open(
        session,
        Surface {
            viewport: Size {
                width: 100.,
                height: 100.,
            },
            ..Default::default()
        },
        &mut Host,
    )
    .unwrap();
    let view = page.snapshot().unwrap();
    let mut scene = DocumentScene::new(Trust::App);
    let f = scene
        .frame(&view, root, 0., [100.; 2], &mut NoPhysics, &mut Rest)
        .unwrap();
    assert_eq!(f.panels.len(), 1);
    assert_eq!(f.panels[0].pixels, Some([100, 100]));
    let id = f.panels[0].id;
    let img = loom_raster_3d::Texture::new(width, pixels.len() / (4 * width), pixels).unwrap();
    scene.driver.panel_pictures(&[(id, Some(&img))]);
    let f = scene
        .frame(&view, root, 0., [100.; 2], &mut NoPhysics, &mut Rest)
        .unwrap();
    assert_eq!(f.picture.detail.panels.len(), 1);
    loom_raster_3d::Renderer::default()
        .draw(f.picture, 100, 100)
        .unwrap()
        .pixels
        .to_vec()
}
#[test]
#[allow(non_snake_case)]
fn testAMeshHidesAPanelAndAPanelHidesAMesh() {
    let pixels = render_panel(
        r##"Mesh(.box).size([1,1,0.2]).material(.unlit("#00ff00")).position([-0.5,0,1])
    Mesh(.box).size([1,1,0.2]).material(.unlit("#00ff00")).position([0.5,0,-1])"##,
        1,
        vec![255, 0, 0, 255],
    );
    for (x, color) in [(40, [0, 255, 0, 255]), (60, [255, 0, 0, 255])] {
        let i = (50 * 100 + x) * 4;
        assert_eq!(pixels[i..i + 4], color);
    }
}
#[test]
#[allow(non_snake_case)]
fn testAClearPartShowsWhatIsBehindAndAThinOneMixesWithIt() {
    let pixels = render_panel(
        r##"Mesh(.box).size([4,4,0.2]).position([0,0,-1]).material(.unlit("#0000ff"))"##,
        2,
        vec![0, 0, 0, 0, 128, 0, 0, 128],
    );
    for (x, color) in [(28, [0, 0, 255, 255]), (71, [128, 0, 127, 255])] {
        let i = (50 * 100 + x) * 4;
        assert_eq!(pixels[i..i + 4], color);
    }
}

#[test]
#[allow(non_snake_case)]
fn testAPanelIsDrawnAtItsWidthAndTheRightWayUp() {
    let colors = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 255, 255],
    ];
    let pixels = render_panel("", 2, colors.concat());
    let read = |x: usize, y: usize| {
        let i = (y * 100 + x) * 4;
        &pixels[i..i + 4]
    };
    for ((x, y), color) in [(28, 28), (71, 28), (28, 71), (71, 71)]
        .into_iter()
        .zip(colors)
    {
        assert_eq!(read(x, y), color);
    }
    for (x, y) in [(24, 50), (75, 50), (50, 24), (50, 75)] {
        assert_eq!(read(x, y), [0, 0, 0, 255]);
    }
}

#[test]
#[allow(non_snake_case)]
fn testTapsNameTheNodeOrTheGround() {
    let bytes = compile(
        r#"Scene3D(camera:.perspective(fov:60,position:[0,3,6],target:[0,0,0])) {
        Mesh(.box).id("left").position([-1,0,0])
        Mesh(.box).id("right").position([1,0,0]).hoverable(false)
    }"#,
    );
    let session = Session::open(
        decode(&bytes, DecodeProfile::Bundled).unwrap(),
        loom_runtime::model::Trust::App,
    )
    .unwrap();
    let root = DocumentScene::containers(&session, 0, None, 4)[0];
    let mut scene = DocumentScene::new(Trust::App);
    scene
        .frame_session(&session, 1, root, 0., [100.; 2], &mut NoPhysics, &mut Rest)
        .unwrap();
    assert_eq!(scene.pointer_hit([35., 50.], false).unwrap().0, "left");
    assert_eq!(scene.pointer_hit([65., 50.], false).unwrap().0, "right");
    let (id, ground) = scene.pointer_hit([50., 50.], false).unwrap();
    assert_eq!(id, "");
    assert!(ground[2].abs() <= 0.01);
    assert!(scene.pointer_hit([50., 0.], false).is_none());
    assert_eq!(scene.pointer_hit([35., 50.], true).unwrap().0, "left");
    assert_eq!(scene.pointer_hit([65., 50.], true).unwrap().0, "");
}
