use super::{Id, Snapshot, Surface, Trust};
use loom_raster_3d::{self as raster, Mesh};
use std::collections::HashMap;

pub(crate) struct Picture {
    pub scene: raster::Scene,
    meshes: HashMap<u32, Mesh>,
    slots: Vec<usize>,
    textures: HashMap<String, raster::Texture>,
    refresh: bool,
}
impl Picture {
    pub fn new(trust: Trust) -> Self {
        let mut scene = raster::Scene::default();
        scene.view.triangles = trust.limits().triangles;
        scene.detail.limits = match trust {
            Trust::User => raster::DetailLimits::USER,
            Trust::App => raster::DetailLimits::APP,
            Trust::Untrusted => raster::DetailLimits::UNTRUSTED,
        };
        Self {
            scene,
            meshes: HashMap::new(),
            slots: Vec::new(),
            textures: HashMap::new(),
            refresh: false,
        }
    }
    pub fn mesh(&mut self, id: u32, value: Option<&Mesh>) -> bool {
        if let Some(mesh) = value {
            self.meshes.insert(id, mesh.clone());
        } else {
            self.meshes.remove(&id);
        }

        self.refresh = true;
        true
    }
    pub fn texture(&mut self, name: &str, texture: Option<&raster::Texture>) {
        if let Some(t) = texture {
            self.textures.insert(name.to_owned(), t.clone());
        } else {
            self.textures.remove(name);
        }
    }
    fn update_slot(
        &mut self,
        slot: usize,
        node: Option<(Id, &super::Placed)>,
        snapshot: &Snapshot<'_>,
    ) {
        let instance = node.and_then(|(id, p)| {
            if !p.shown || p.bounds.is_none() {
                return None;
            }
            let Surface {
                mesh,
                color,
                material,
                metalness,
                roughness,
                ..
            } = snapshot.surface(id)?;
            Some(raster::Instance {
                mesh: self.meshes.get(&mesh)?.clone(),
                transform: p.instance,
                color,
                surface: raster::Surface::new(material as u8, roughness, metalness),
            })
        });
        match (self.slots.binary_search(&slot), instance) {
            (Ok(i), Some(inst)) => self.scene.instances[i] = inst,
            (Err(i), Some(inst)) => {
                self.slots.insert(i, slot);
                self.scene.instances.insert(i, inst);
            }
            (Ok(i), None) => {
                self.slots.remove(i);
                self.scene.instances.remove(i);
            }
            _ => (),
        }
    }
    pub fn sync(&mut self, snapshot: &Snapshot<'_>) {
        self.scene.detail.emitters.clear();
        for (_, emitter) in snapshot.emitters() {
            let spec = emitter.spec();
            let Some(texture) = self.textures.get(&spec.image) else {
                continue;
            };
            for &particle in emitter.particles() {
                let i = spec.instance(particle);
                self.scene.detail.emitters.push(raster::Emitter {
                    sprite: texture.clone(),
                    place: i.place,
                    motion: i.motion,
                    color: i.color,
                    extra: i.extra,
                    facing: spec.facing,
                    additive: spec.additive,
                });
            }
        }
        if self.refresh {
            self.slots.clear();
            self.scene.instances.clear();
            for i in 0..snapshot.capacity() {
                self.update_slot(i, snapshot.at(i), snapshot)
            }
            self.refresh = false;
        } else {
            for id in snapshot.removed {
                self.update_slot(id.index as usize, None, snapshot)
            }
            for &i in snapshot.changed {
                self.update_slot(i, snapshot.at(i), snapshot)
            }
        }
    }
}

pub fn generated_mesh(
    source: loom_terrain_particles::Mesh,
    trust: Trust,
) -> Result<Mesh, raster::Error> {
    let limit = trust.limits().triangles * 3;
    if source.vertices.len() > limit || source.indices.len() > limit {
        return Err(raster::Error::Limit);
    }
    let vertices = source
        .vertices
        .into_iter()
        .map(|v| {
            let [x, y, z, _] = v.normal.to_le_bytes();
            raster::Vertex {
                position: v.position,
                normal: [x, y, z].map(|n| (n as i8) as f32 / 127.),
                color: v.color,
                uv: [0.; 2],
            }
        })
        .collect();
    Mesh::new(vertices, source.indices)
}

impl super::Submesh<'_> {
    pub fn into_raster_mesh(self, trust: Trust) -> Result<Mesh, raster::Error> {
        let count = self.positions.len();
        let limits = trust.payload_limits();
        if count > limits.vertices || self.indices.len() > limits.triangles * 3 {
            return Err(raster::Error::Limit);
        }
        if self.normals.len() != count {
            return Err(raster::Error::InvalidMesh);
        }
        let colored = self.colors.len() == count * 4;
        let textured = self.uv.len() == count;
        let skinned = self.weights.len() == count && self.joints.len() == count * 4;
        let mut bindings = Vec::with_capacity(count);
        let mut vertices = Vec::with_capacity(count);
        for (i, (position, normal)) in self.positions.into_iter().zip(self.normals).enumerate() {
            let packed = self.cards.get(i).copied().unwrap_or(0);
            bindings.push(raster::Binding {
                joints: if skinned {
                    std::array::from_fn(|k| u16::from_le_bytes(self.joints[i * 4 + k]))
                } else {
                    [0; 4]
                },
                weights: if skinned {
                    self.weights[i]
                } else {
                    [1., 0., 0., 0.]
                },
                card: [packed as i16, (packed >> 16) as i16],
            });
            vertices.push(raster::Vertex {
                position,
                normal,
                color: if colored {
                    u32::from_le_bytes(std::array::from_fn(|k| self.colors[i * 4 + k]))
                } else {
                    u32::MAX
                },
                uv: if textured { self.uv[i] } else { [0.; 2] },
            });
        }
        Mesh::model(vertices, self.indices, bindings)
    }
}
