use super::*;
use loom_raster_3d::Light;
pub struct Driver {
    pub scene: Scene,
    pub camera: GameCamera,
    pub config: Config,
    pub budget: TickBudget,
    pub pointer: Pointer,
    pub navigation: Navigation,
    pub phases: Phases,
    picture: crate::raster::Picture,
    pub time: f64,
    pub paused: bool,
    pub ticking: bool,
    pub wind: V,
    pub shadows: bool,
    last_tick: f64,
    limit: f64,
}
pub struct Frame<'a> {
    pub snapshot: Snapshot<'a>,
    pub projection: Projection,
    pub light: &'a Light,
    pub picture: &'a loom_raster_3d::Scene,
    pub tick: Option<f64>,
    pub lively: bool,
}
impl Driver {
    pub const MAX_SCENES: usize = 4;
    pub fn new(trust: Trust) -> Self {
        Self {
            scene: Scene::new(trust),
            camera: GameCamera::default(),
            config: Config::default(),
            budget: TickBudget::new(trust, f64::NAN),
            pointer: Pointer::default(),
            navigation: Navigation::default(),
            phases: Phases::default(),
            picture: crate::raster::Picture::new(trust),
            time: 0.,
            paused: false,
            ticking: true,
            wind: [0.; 3],
            shadows: true,
            last_tick: 0.,
            limit: trust.limits().ticks as f64,
        }
    }
    pub fn texture(&mut self, name: &str, texture: Option<&loom_raster_3d::Texture>) {
        self.picture.texture(name, texture)
    }
    pub fn mesh(&mut self, id: u32, asset: Option<&loom_raster_3d::Mesh>) -> bool {
        self.picture.mesh(id, asset)
    }
    pub fn frame(
        &mut self,
        elapsed: f64,
        size: [f32; 2],
        commands: &[Command],
        physics: &mut impl Physics,
        poses: &mut impl ModelPoses,
    ) -> Frame<'_> {
        let step = if self.paused || !elapsed.is_finite() {
            0.
        } else {
            elapsed.clamp(0., 0.1)
        };
        self.time += step;
        let snapshot = self
            .scene
            .evaluate(self.time, step as f32, commands, physics, poses);
        let c = self.config.effective(60.);
        let camera = self.camera.look(&snapshot, step, None);
        let projection = camera.project(size);
        self.phases
            .advance(self.time, self.wind, c.gust, c.atmosphere.velocity);
        self.picture.sync(&snapshot);
        let picture = &mut self.picture.scene;
        let view = &mut picture.view;
        view.eye = camera.position;
        view.view_proj = projection.matrix;
        view.right = projection.right;
        view.up = projection.up;
        view.background = c.background;
        view.linear = c.linear;
        view.ascii = c.ascii;
        view.vignette = c.vignette;
        view.clouds_moving = self.phases.moving;
        picture.detail.time = self.time;
        picture.detail.phases = loom_raster_3d::Phases {
            gust: self.phases.gust,
            wind: self.phases.wind,
            gust_turns: self.phases.turns,
            sway: self.phases.sway,
            direction: self.phases.direction,
        };
        picture.detail.frost = c.frost;
        picture.detail.wetness = c.wetness;
        let active = snapshot.lighting(&mut view.light, c.linear);
        c.atmosphere.configure(&mut view.light, &self.phases);
        view.light.fog = c.fog;
        view.light.fog_color = rgb(c.fog_color.unwrap_or(c.background));
        view.light.projection = (active && self.shadows)
            .then(|| projection.shadow(view.light.towards_sun.map(|x| -x), c.fog.map(|f| f[1])));
        let interval = [self.limit, c.tick_fps]
            .into_iter()
            .filter(|v| *v > 0.)
            .reduce(f64::min)
            .map_or(0., |r| 1. / r * 0.999);
        let elapsed = self.time - self.last_tick;
        let tick = if !self.paused && self.ticking && elapsed >= interval {
            self.last_tick = self.time;
            Some((elapsed.min(0.25) * 10000.).round() / 10000.)
        } else {
            None
        };
        let lively = snapshot.moving
            || snapshot.tweening
            || !self.camera.settled
            || snapshot.emitters().any(|(_, e)| e.active());
        Frame {
            snapshot,
            light: &picture.view.light,
            picture,
            projection,
            tick,
            lively,
        }
    }
}
