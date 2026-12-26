pub(crate) const PI: f32 = std::f32::consts::PI.next_down();
const TAU: f32 = 2.0 * PI;

pub type Vec3 = [f32; 3];
pub type Quat = [f32; 4];
pub type Mat4 = [[f32; 4]; 4];

pub const IDENTITY: Quat = [0.0, 0.0, 0.0, 1.0];
pub const IDENTITY_MATRIX: Mat4 = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];
pub(crate) const SIDE: Vec3 = [1.0, 0.0, 0.0];
pub(crate) const UP: Vec3 = [0.0, 1.0, 0.0];
pub(crate) const DOWN: Vec3 = [0.0, -1.0, 0.0];
pub(crate) const FORWARD: Vec3 = [0.0, 0.0, 1.0];

pub(crate) fn add<const N: usize>(a: [f32; N], b: [f32; N]) -> [f32; N] {
    std::array::from_fn(|i| a[i] + b[i])
}

pub(crate) fn sub<const N: usize>(a: [f32; N], b: [f32; N]) -> [f32; N] {
    std::array::from_fn(|i| a[i] - b[i])
}

pub(crate) fn scale<const N: usize>(a: [f32; N], k: f32) -> [f32; N] {
    a.map(|x| x * k)
}

fn dot4(a: Quat, b: Quat) -> f32 {
    ((a[0] * b[0] + a[1] * b[1]) + a[2] * b[2]) + a[3] * b[3]
}

pub(crate) fn dot(a: Vec3, b: Vec3) -> f32 {
    (a[0] * b[0] + a[1] * b[1]) + a[2] * b[2]
}

pub(crate) fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn length(v: Vec3) -> f32 {
    dot(v, v).sqrt()
}

pub fn normalized(v: Vec3, fallback: Vec3) -> Vec3 {
    let len = length(v);
    if len > 1e-8 && len.is_finite() {
        v.map(|x| x / len)
    } else {
        fallback
    }
}

fn unit(v: Vec3) -> Vec3 {
    let len = length(v);
    v.map(|x| x / len)
}

pub(crate) fn unit_quat(q: Quat) -> Quat {
    let len = dot4(q, q).sqrt();
    q.map(|x| x / len)
}

pub(crate) fn inverse_quat(q: Quat) -> Quat {
    let len = dot4(q, q);
    [-q[0], -q[1], -q[2], q[3]].map(|x| x / len)
}

fn xyz([x, y, z, _]: Quat) -> Vec3 {
    [x, y, z]
}

pub(crate) fn mul_quat(a: Quat, b: Quat) -> Quat {
    let a_imag = xyz(a);
    let b_imag = xyz(b);
    let [x, y, z] = add(
        add(scale(b_imag, a[3]), scale(a_imag, b[3])),
        cross(a_imag, b_imag),
    );
    [x, y, z, a[3] * b[3] - dot(a_imag, b_imag)]
}

pub(crate) fn act(q: Quat, v: Vec3) -> Vec3 {
    let u = xyz(q);
    let s = q[3];
    add(
        add(scale(u, 2.0 * dot(u, v)), scale(v, s * s - dot(u, u))),
        scale(cross(u, v), 2.0 * s),
    )
}

pub fn axis_angle(angle: f32, axis: Vec3) -> Quat {
    let half = angle / 2.0;
    let [x, y, z] = scale(axis, half.sin());
    [x, y, z, half.cos()]
}

pub fn from_to(a: Vec3, b: Vec3) -> Quat {
    fn half_turn(from: Vec3, half: Vec3) -> Quat {
        let [x, y, z] = cross(from, half);
        [x, y, z, dot(from, half)]
    }

    let u = normalized(a, FORWARD);
    let v = normalized(b, FORWARD);
    let cosine = dot(u, v);
    if cosine > 0.999_999 {
        return IDENTITY;
    }
    if cosine < -0.999_999 {
        let mut axis = cross(SIDE, u);
        if length(axis) < 1e-4 {
            axis = cross(UP, u);
        }
        return axis_angle(PI, unit(axis));
    }
    let half = unit(add(u, v));
    if cosine >= 0.0 {
        half_turn(u, half)
    } else {
        mul_quat(
            half_turn(half, unit(add(half, v))),
            half_turn(u, unit(add(u, half))),
        )
    }
}

pub(crate) fn slerp(from: Quat, to: Quat, t: f32) -> Quat {
    fn sinc(x: f32) -> f32 {
        if x == 0.0 { 1.0 } else { x.sin() / x }
    }

    let to = if dot4(from, to) >= 0.0 {
        to
    } else {
        to.map(|x| -x)
    };
    let diff = sub(from, to);
    let sum = add(from, to);
    let angle = 2.0 * dot4(diff, diff).sqrt().atan2(dot4(sum, sum).sqrt());
    let k = 1.0 / sinc(angle);
    let from_weight = sinc((1.0 - t) * angle) * k * (1.0 - t);
    let to_weight = sinc(t * angle) * k * t;
    unit_quat(add(scale(from, from_weight), scale(to, to_weight)))
}

pub fn limited(q: Quat, max_angle: f32) -> Quat {
    let angle = 2.0 * length(xyz(q)).atan2(q[3]);
    if angle > max_angle && angle > 1e-6 {
        slerp(IDENTITY, q, max_angle / angle)
    } else {
        q
    }
}

pub fn wrap(angle: f32) -> f32 {
    let mut x = angle % TAU;
    if x > PI {
        x -= TAU;
    }
    if x < -PI {
        x += TAU;
    }
    x
}

pub fn approach(dt: f32, rate: f32) -> f32 {
    if dt > 0.0 {
        1.0 - (-dt * rate).exp()
    } else {
        0.0
    }
}

pub fn compose(translation: Vec3, [x, y, z, w]: Quat, [sx, sy, sz]: Vec3) -> Mat4 {
    let (xx, yy, zz) = (x * x, y * y, z * z);
    let (xy, xz, yz) = (x * y, x * z, y * z);
    let (xw, yw, zw) = (x * w, y * w, z * w);
    [
        [
            (1.0 - 2.0 * (yy + zz)) * sx,
            2.0 * (xy + zw) * sx,
            2.0 * (xz - yw) * sx,
            0.0,
        ],
        [
            2.0 * (xy - zw) * sy,
            (1.0 - 2.0 * (zz + xx)) * sy,
            2.0 * (yz + xw) * sy,
            0.0,
        ],
        [
            2.0 * (xz + yw) * sz,
            2.0 * (yz - xw) * sz,
            (1.0 - 2.0 * (yy + xx)) * sz,
            0.0,
        ],
        [translation[0], translation[1], translation[2], 1.0],
    ]
}

fn transform(m: Mat4, [x, y, z, w]: Quat) -> Quat {
    add(
        add(add(scale(m[0], x), scale(m[1], y)), scale(m[2], z)),
        scale(m[3], w),
    )
}

pub fn multiply(left: Mat4, right: Mat4) -> Mat4 {
    right.map(|column| transform(left, column))
}

pub fn translation(m: Mat4) -> Vec3 {
    xyz(m[3])
}

pub fn point(m: Mat4, [x, y, z]: Vec3) -> Vec3 {
    xyz(transform(m, [x, y, z, 1.0]))
}

pub fn direction(m: Mat4, [x, y, z]: Vec3) -> Vec3 {
    xyz(transform(m, [x, y, z, 0.0]))
}

pub fn rotation(m: Mat4) -> Quat {
    let [a, b, c] = [xyz(m[0]), xyz(m[1]), xyz(m[2])];
    let (la, lb, lc) = (length(a), length(b), length(c));
    if !(la > 1e-8 && lb > 1e-8 && lc > 1e-8) {
        return IDENTITY;
    }
    let [ax, ay, az] = a.map(|x| x / la);
    let [bx, by, bz] = b.map(|x| x / lb);
    let [cx, cy, cz] = c.map(|x| x / lc);
    let trace = ax + by + cz;
    let q = if trace >= 0.0 {
        let r = 2.0 * (1.0 + trace).sqrt();
        [(bz - cy) / r, (cx - az) / r, (ay - bx) / r, r / 4.0]
    } else if ax >= by && ax >= cz {
        let r = 2.0 * (1.0 - by - cz + ax).sqrt();
        [r / 4.0, (ay + bx) / r, (az + cx) / r, (bz - cy) / r]
    } else if by >= cz {
        let r = 2.0 * (1.0 - ax - cz + by).sqrt();
        [(ay + bx) / r, r / 4.0, (bz + cy) / r, (cx - az) / r]
    } else {
        let r = 2.0 * (1.0 - ax - by + cz).sqrt();
        [(az + cx) / r, (bz + cy) / r, r / 4.0, (ay - bx) / r]
    };
    unit_quat(q)
}

pub fn inverse([a, b, c, d]: Mat4) -> Option<Mat4> {
    fn pairs([ax, ay, az, aw]: Quat, [bx, by, bz, bw]: Quat) -> [f32; 6] {
        [
            ax * by - bx * ay,
            ax * bz - bx * az,
            ax * bw - bx * aw,
            ay * bz - by * az,
            ay * bw - by * aw,
            az * bw - bz * aw,
        ]
    }

    let [l0, l1, l2, l3, l4, l5] = pairs(a, b);
    let [u0, u1, u2, u3, u4, u5] = pairs(c, d);
    let det = (l0 * u5 - l1 * u4 + l2 * u3) + l3 * u2 - l4 * u1 + l5 * u0;
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    let [cx, cy, cz, cw] = c;
    let [dx, dy, dz, dw] = d;
    let result = [
        [
            by * u5 - bz * u4 + bw * u3,
            az * u4 - ay * u5 - aw * u3,
            dy * l5 - dz * l4 + dw * l3,
            cz * l4 - cy * l5 - cw * l3,
        ],
        [
            bz * u2 - bx * u5 - bw * u1,
            ax * u5 - az * u2 + aw * u1,
            dz * l2 - dx * l5 - dw * l1,
            cx * l5 - cz * l2 + cw * l1,
        ],
        [
            bx * u4 - by * u2 + bw * u0,
            ay * u2 - ax * u4 - aw * u0,
            dx * l4 - dy * l2 + dw * l0,
            cy * l2 - cx * l4 - cw * l0,
        ],
        [
            by * u1 - bx * u3 - bz * u0,
            ax * u3 - ay * u1 + az * u0,
            dy * l1 - dx * l3 - dz * l0,
            cx * l3 - cy * l1 + cz * l0,
        ],
    ]
    .map(|col| scale(col, 1.0 / det));
    result
        .iter()
        .flatten()
        .all(|v| v.is_finite())
        .then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opposite_parallel_and_zero_directions() {
        assert_eq!(from_to([0.0; 3], [0.0; 3]), IDENTITY);
        assert_eq!(from_to(SIDE, [4.0, 0.0, 0.0]), IDENTITY);
        let opposite = from_to(SIDE, [-1.0, 0.0, 0.0]);
        assert_eq!(opposite, axis_angle(PI, [0.0, 0.0, -1.0]));
        assert_eq!(limited(opposite, 0.0), IDENTITY);
        assert_eq!(limited(opposite, TAU), opposite);
        assert_eq!(wrap(-TAU).to_bits(), (-0.0_f32).to_bits());
        assert_eq!(wrap(PI), PI);
        assert_eq!(wrap(-PI), -PI);
    }

    #[test]
    fn affine_columns_and_singular_inverse() {
        let m = compose([1.0, -2.0, 3.0], IDENTITY, [0.25, 4.0, 2.0]);
        assert_eq!(translation(m), [1.0, -2.0, 3.0]);
        assert_eq!(direction(m, [2.0, 3.0, 1.0]), [0.5, 12.0, 2.0]);
        assert_eq!(point(m, [2.0, 3.0, 1.0]), [1.5, 10.0, 5.0]);
        assert_eq!(
            inverse(m).map(|inv| multiply(inv, m)),
            Some(IDENTITY_MATRIX)
        );
        let singular = compose([1.0; 3], IDENTITY, [1.0, 0.0, 1.0]);
        assert_eq!(rotation(singular), IDENTITY);
        assert_eq!(inverse(singular), None);
    }
}
