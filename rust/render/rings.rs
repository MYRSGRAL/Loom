use super::super::{self as host, Step};
use super::{Batch, Error, GradientPicture, Quad, placement, stage, transform::contour};
use loom_render::{
    geometry::Affine,
    radial::{MAX_INKS, Order, rings},
};

fn ellipse(transform: Affine, center: [f64; 2], radius: [f64; 2], step: usize, count: usize) {
    if step == 0 {
        return;
    }
    let k = step as f64 / count as f64;
    let [x, y] = center;
    let [rx, ry] = radius.map(|v| v * k);
    let (kx, ky) = (rx * 0.5522847498, ry * 0.5522847498);
    let point = |x, y| {
        let (x, y) = transform.apply(x, y);
        [host::finite(x as f32), host::finite(y as f32)]
    };
    let curve = |ax, ay, bx, by, x, y| {
        let [ax, ay] = point(ax, ay);
        let [bx, by] = point(bx, by);
        let [x, y] = point(x, y);
        Step::Cubic([ax, ay, bx, by, x, y])
    };
    stage(|s| {
        let [start, top] = point(x + rx, y);
        s.steps.extend([
            Step::Move(start, top),
            curve(x + rx, y + ky, x + kx, y + ry, x, y + ry),
            curve(x - kx, y + ry, x - rx, y + ky, x - rx, y),
            curve(x - rx, y - ky, x - kx, y - ry, x, y - ry),
            curve(x + kx, y - ry, x + rx, y - ky, x + rx, y),
            Step::Close,
        ]);
    });
}

impl Batch<'_> {
    pub(super) fn rings(
        &mut self,
        p: GradientPicture,
        transform: Affine,
        opacity: f64,
    ) -> Result<(), Error> {
        let f = p.shape.frame;
        let [rx, ry] = p.radius.ok_or(Error::Geometry)?;
        let radius = [rx * f.width, ry * f.height];
        let center = [f.x + p.center[0] * f.width, f.y + p.center[1] * f.height];
        let stops = p
            .gradient
            .stops
            .slice(self.list.stops)
            .ok_or(Error::Index)?;
        let mut inks = [(0., [0.; 4]); 256];
        for (dest, stop) in inks.iter_mut().zip(stops) {
            let mut color = stop.color.to_be_bytes().map(|v| f64::from(v) / 255.);
            color[3] *= opacity;
            *dest = (f64::from(stop.at), color);
        }
        let mut palette = [[0.; 4]; MAX_INKS];
        let reach = radius[0].max(radius[1]) * transform.magnitude();
        let Some((order, count)) = rings(&inks[..stops.len()], reach, &mut palette) else {
            return Ok(());
        };
        self.spend(count + 1)?;
        let [x, y, w, h] = placement(transform.bounds(f));
        host::loom_clip_push(x, y, w, h);
        let outline = || {
            contour(
                Quad {
                    shape: p.shape,
                    ..Default::default()
                },
                0.,
                transform,
            )
        };
        let ring = |i| ellipse(transform, center, radius, i, count);
        for (i, &ink) in palette[..=count].iter().enumerate() {
            if ink[3] <= 0. {
                continue;
            }
            match order {
                Order::Inward if i == 0 => outline(),
                Order::Inward => {
                    host::loom_path_begin();
                    ring(count + 1 - i);
                }
                Order::Outward => {
                    outline();
                    ring(i);
                }
                Order::Apart if i == count => {
                    outline();
                    ring(count);
                }
                Order::Apart => {
                    host::loom_path_begin();
                    ring(i + 1);
                    ring(i);
                }
            }
            let packed = u32::from_be_bytes(ink.map(|v| (v * 255.).round() as u8));
            host::loom_path_fill(packed, true);
        }
        host::loom_clip_pop();
        Ok(())
    }
}
