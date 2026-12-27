use super::{Matrix, V4};

pub(super) fn transform(matrix: Matrix, column: V4) -> V4 {
    std::array::from_fn(|i| {
        let xy = matrix[1][i].mul_add(column[1], matrix[0][i] * column[0]);
        let xyz = matrix[2][i].mul_add(column[2], xy);
        matrix[3][i].mul_add(column[3], xyz)
    })
}

pub(super) fn multiply(left: Matrix, right: Matrix) -> Matrix {
    right.map(|column| transform(left, column))
}

pub(super) fn reciprocal_root(x: f32) -> f32 {
    if !x.is_normal() {
        if x.is_subnormal() && x > 0. {
            return reciprocal_root(x * 16777216.) * 4096.;
        }
        return 1. / x.sqrt();
    }
    let bits = x.to_bits();
    let exponent = (bits >> 23) as i32 - 127;
    let bucket = ((bits >> 16) & 127) + 128;
    let midpoint = (bucket as f64 + 0.5) / 128. * (1 + exponent.rem_euclid(2)) as f64;
    let estimate = (512. / midpoint.sqrt()).round() as f32;
    let power = f32::from_bits(((127 - exponent.div_euclid(2) - 9) as u32) << 23);
    let mut r = estimate * power;
    for _ in 0..2 {
        r *= (-x).mul_add(r * r, 3.) * 0.5;
    }
    r
}

pub(super) fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| {
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        a[j].mul_add(b[k], -a[k] * b[j])
    })
}
