#![forbid(unsafe_code)]
#![allow(non_snake_case)]
use loom_scene_3d::voxel_mesh;
use loom_terrain_particles::{Mesh, Vertex};
#[test]
fn testAQuadIsSplitAlongTheAskedDiagonal() {
    let v = std::array::from_fn(|i| Vertex::new([i as f32, 0., 0.], [0., 1., 0.], i as u32));
    let mut m = Mesh::default();
    for flip in [false, true] {
        m.quad_vertices(v, flip).unwrap()
    }
    assert_eq!(m.vertices, [v, v].concat());
    assert_eq!(m.indices, [0, 1, 2, 0, 2, 3, 5, 6, 7, 5, 7, 4])
}
#[test]
fn testBoundsCoverOnlyTheFilledCells() {
    let mut cells = [0; 120];
    for x in 2..=3 {
        for z in 0..2 {
            cells[24 + z * 6 + x] = 7
        }
    }
    let m = voxel_mesh([6, 5, 4], &cells, &[0; 64], 0.5, true);
    assert_eq!(m.triangles(), 12);
    assert_eq!(m.lo, [-0.5, 0.5, -1.]);
    assert_eq!(m.hi, [0.5, 1., 0.])
}
#[test]
fn testEmptyAndInvalidModelsHaveNoTriangles() {
    for (size, cells) in [
        ([3, 4, 5], vec![0; 60]),
        ([65, 1, 1], vec![1; 65]),
        ([usize::MAX; 3], vec![]),
        ([1; 3], vec![2]),
    ] {
        let m = voxel_mesh(size, &cells, &[0, 1], 1., true);
        assert!(m.vertices.is_empty() && m.indices.is_empty());
        assert_eq!([m.lo, m.hi], [[0.; 3]; 2])
    }
}

struct Dice(u64);
impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % sides
    }
}
fn compare_cells(size: [usize; 3], cells: &[u8], ao: bool) {
    let palette: Vec<_> = (0u32..64).map(|x| x.wrapping_mul(0x9e3779b1)).collect();
    let actual = voxel_mesh(size, cells, &palette, 0.37, ao);
    let mut expected = Mesh::default();
    let at = |p: [isize; 3]| {
        if (0..3).any(|a| p[a] < 0 || p[a] >= size[a] as isize) {
            0
        } else {
            cells[p[0] as usize + size[0] * (p[2] as usize + size[2] * p[1] as usize)]
        }
    };
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let (width, height) = (size[u], size[v]);
        for direction in [1, -1] {
            for slice in 0..size[axis] {
                let mut sides = vec![None; width * height];
                for j in 0..height {
                    for i in 0..width {
                        let mut p = [0isize; 3];
                        p[axis] = slice as isize;
                        p[u] = i as isize;
                        p[v] = j as isize;
                        let color = at(p);
                        p[axis] += direction;
                        if color == 0 || at(p) != 0 {
                            continue;
                        }
                        let levels = [(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(a, b)| {
                            let (mut x, mut y, mut xy) = (p, p, p);
                            x[u] += a;
                            y[v] += b;
                            xy[u] += a;
                            xy[v] += b;
                            let (x, y, z) = (at(x) > 0, at(y) > 0, at(xy) > 0);
                            if !ao {
                                3
                            } else if x && y {
                                0
                            } else {
                                3 - x as u8 - y as u8 - z as u8
                            }
                        });
                        sides[j * width + i] = Some((color, levels))
                    }
                }
                for j in 0..height {
                    for i in 0..width {
                        let key = sides[j * width + i];
                        let Some((color, levels)) = key else { continue };
                        let mut w = 1;
                        let mut h = 1;
                        while i + w < width && sides[j * width + i + w] == key {
                            w += 1
                        }
                        while j + h < height
                            && (i..i + w).all(|k| sides[(j + h) * width + k] == key)
                        {
                            h += 1
                        }
                        for y in j..j + h {
                            sides[y * width + i..y * width + i + w].fill(None)
                        }
                        let mut n = [0.; 3];
                        n[axis] = direction as f32;
                        let corners = [(i, j), (i + w, j), (i + w, j + h), (i, j + h)];
                        let mut verts = std::array::from_fn(|k| {
                            let mut p = [-(size[0] as f32) / 2., 0., -(size[2] as f32) / 2.];
                            p[u] += corners[k].0 as f32;
                            p[v] += corners[k].1 as f32;
                            p[axis] += (slice + (direction > 0) as usize) as f32;
                            let shade = [0.55, 0.72, 0.87, 1.][levels[k] as usize];
                            Vertex::new(
                                p.map(|v| v * 0.37),
                                n,
                                (palette[color as usize] & 0xffffff)
                                    | (((shade * 255.) as u32) << 24),
                            )
                        });
                        if direction < 0 {
                            verts.swap(1, 3)
                        }
                        expected
                            .quad_vertices(verts, levels[0] + levels[2] < levels[1] + levels[3])
                            .unwrap();
                    }
                }
            }
        }
    }
    expected.compute_bounds();
    assert_eq!(actual.vertices, expected.vertices);
    assert_eq!(actual.indices, expected.indices);
    assert_eq!([actual.lo, actual.hi], [expected.lo, expected.hi])
}
#[test]
fn testRandomModelsMatchTheCellByCellMesh() {
    let mut dice = Dice(41);
    for _ in 0..150 {
        let size = [0; 3].map(|_| 1 + dice.roll(12));
        let full = 1 + dice.roll(8);
        let colors = [1, 2, 63][dice.roll(3)];
        let ao = dice.roll(4) != 0;
        let cells = (0..size.iter().product())
            .map(|_| {
                if dice.roll(8) < full {
                    1 + dice.roll(colors) as u8
                } else {
                    0
                }
            })
            .collect::<Vec<_>>();
        compare_cells(size, &cells, ao)
    }
}
#[test]
fn testTheLargestSidesMatchTheCellByCellMesh() {
    for size in [
        [64, 3, 2],
        [2, 64, 3],
        [3, 2, 64],
        [64, 64, 1],
        [1, 63, 64],
        [64, 1, 63],
    ] {
        let mut dice = Dice((size[0] * 64 + size[1]) as u64);
        for holes in [0, 40, 3] {
            let cells = (0..size.iter().product())
                .map(|_| !(holes > 0 && dice.roll(holes) == 0) as u8)
                .collect::<Vec<_>>();
            compare_cells(size, &cells, true)
        }
    }
}
