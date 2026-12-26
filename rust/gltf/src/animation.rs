use super::{math::*, scene::sanitize, skin::Skeleton, *};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

#[derive(Copy, Clone, PartialEq, Eq, Hash)]
pub(super) enum Mode {
    Linear,
    Step,
    Cubic,
}
#[derive(Copy, Clone)]
pub(super) struct Sampler {
    pub input: usize,
    pub output: usize,
    pub mode: Mode,
}
pub(super) struct Animation {
    pub name: String,
    pub samplers: Vec<Sampler>,
    channels: BTreeMap<usize, [Option<usize>; 3]>,
    pub weights: BTreeMap<usize, usize>,
}
pub(super) struct Animations {
    pub entries: Vec<Animation>,
    pub animated: Vec<bool>,
    pub morphed: Vec<bool>,
}
pub(super) struct Clip {
    pub name: String,
    pub duration: f32,
    pub tracks: Vec<(usize, Arc<Track>)>,
    pub index: usize,
}
pub(super) struct Track {
    pub times: Arc<[f32]>,
    pub values: [Vec<f32>; 3],
}
#[derive(Clone)]
pub(super) struct Data {
    pub times: Arc<[f32]>,
    pub values: Arc<[f32]>,
    pub mode: Mode,
    pub components: usize,
}
fn list<'r, 'a>(o: &'r Object<'a>, key: &str, limit: usize) -> Result<Vec<&'r Object<'a>>> {
    o.list(key, limit).map_err(|e| match e {
        Malformed(s) => Malformed(s.replacen(key, &format!("animation {key}"), 1)),
        LimitExceeded(_) => LimitExceeded(format!("more than {limit} animation {key}")),
        _ => e,
    })
}
impl Animations {
    pub fn new(
        root: &Object<'_>,
        nodes: usize,
        store: &Store<'_>,
        options: Options,
    ) -> Result<Self> {
        let mut animated = vec![false; nodes];
        let mut morphed = vec![false; nodes];
        let mut entries = Vec::new();
        let mut left = options.channels;
        let count = store.accessors().len();
        for (ai, a) in root
            .list("animations", options.animations.saturating_mul(4))?
            .into_iter()
            .enumerate()
        {
            let mut samplers = Vec::new();
            for (si, s) in list(a, "samplers", options.channels)?
                .into_iter()
                .enumerate()
            {
                let what = format!("animation {ai} sampler {si}");
                let input = s.required("input", count, &what)?;
                let output = s.required("output", count, &what)?;
                let mode = match s.string("interpolation").unwrap_or("LINEAR") {
                    "LINEAR" => Mode::Linear,
                    "STEP" => Mode::Step,
                    "CUBICSPLINE" => Mode::Cubic,
                    _ => return Err(Malformed(format!("{what} interpolation is invalid"))),
                };
                samplers.push(Sampler {
                    input,
                    output,
                    mode,
                })
            }
            let items = list(a, "channels", options.channels)?;
            left = left.checked_sub(items.len()).ok_or_else(|| {
                LimitExceeded(format!("more than {} animation channels", options.channels))
            })?;
            let mut weights = BTreeMap::new();
            let mut channels = BTreeMap::new();
            for (ci, c) in items.iter().enumerate() {
                let what = format!("animation {ai} channel {ci}");
                let sampler = c.required("sampler", samplers.len(), &what)?;
                let t = c
                    .object("target")
                    .ok_or_else(|| Malformed(format!("{what} has no target")))?;
                let Some(node) = t.optional("node", nodes, &what)? else {
                    continue;
                };
                let path = match t.string("path") {
                    Some("translation") => 0,
                    Some("rotation") => 1,
                    Some("scale") => 2,
                    Some("weights") => {
                        weights.insert(node, sampler);
                        morphed[node] = true;
                        continue;
                    }
                    _ => return Err(Malformed(format!("{what} path is invalid"))),
                };
                channels.entry(node).or_insert([None; 3])[path] = Some(sampler);
                animated[node] = true
            }
            let name = sanitize(
                a.string("name"),
                &format!("animation{ai}"),
                options.limits.name_bytes,
            );
            entries.push(Animation {
                name,
                samplers,
                channels,
                weights,
            })
        }
        Ok(Self {
            entries,
            animated,
            morphed,
        })
    }
    pub fn clips(
        &self,
        store: &mut Store<'_>,
        skeleton: &Skeleton,
        limits: Limits,
    ) -> Result<Vec<Clip>> {
        let mut clips = Vec::new();
        let mut names = HashSet::new();
        let mut left = limits.total_keys;
        for (ai, a) in self.entries.iter().enumerate() {
            let mut tracks = Vec::new();
            let mut duration = 0f32;
            let mut cache = HashMap::<(usize, usize), Data>::new();
            let mut sampled = HashMap::<[Option<usize>; 3], Arc<Track>>::new();
            let mut clocks = HashMap::<Vec<(usize, Mode)>, Arc<[f32]>>::new();
            for (&node, &slots) in &a.channels {
                let joints = &skeleton.by_node[node];
                if joints.is_empty() {
                    continue;
                }
                let track = if let Some(v) = sampled.get(&slots) {
                    v.clone()
                } else {
                    let mut data = [None, None, None];
                    for (path, &sampler) in slots.iter().enumerate() {
                        let Some(i) = sampler else { continue };
                        let key = (i, path);
                        if let Some(d) = cache.get(&key) {
                            data[path] = Some(d.clone());
                            continue;
                        }
                        let d = a.samplers[i].data(
                            store,
                            path == 1,
                            limits,
                            &format!("animation {ai} sampler {i}"),
                        )?;
                        cache.insert(key, d.clone());
                        data[path] = Some(d)
                    }
                    let present = data.iter().flatten().collect::<Vec<_>>();
                    let key: Vec<_> = slots
                        .iter()
                        .flatten()
                        .map(|&i| {
                            let s = a.samplers[i];
                            (s.input, s.mode)
                        })
                        .collect();
                    let merged = clocks.entry(key).or_insert_with(|| merge(&present).into());
                    let times = track_times(merged, &present, limits.keys_per_track)?;
                    let Some(&end) = times.last() else { continue };
                    duration = duration.max(end);
                    let values = data.map(|s| s.map_or_else(Vec::new, |d| d.sampled(&times)));
                    let track = Arc::new(Track { times, values });
                    sampled.insert(slots, track.clone());
                    track
                };
                for &j in joints {
                    left = left.checked_sub(track.times.len()).ok_or_else(|| {
                        LimitExceeded(format!("more than {} keyframes", limits.total_keys))
                    })?;
                    tracks.push((j, track.clone()))
                }
            }
            if tracks.is_empty() {
                continue;
            }
            if duration > limits.duration {
                return Err(LimitExceeded(format!(
                    "animation {ai} is longer than {:.1} s",
                    limits.duration
                )));
            }
            let name = unique(&a.name, ai, &mut names, limits);
            tracks.sort_unstable_by_key(|t| t.0);
            clips.push(Clip {
                name,
                duration,
                tracks,
                index: ai,
            });
            if clips.len() > limits.clips {
                return Err(LimitExceeded(format!(
                    "more than {} animations",
                    limits.clips
                )));
            }
        }
        Ok(clips)
    }
}
pub(super) fn unique(
    raw: &str,
    index: usize,
    names: &mut HashSet<String>,
    limits: Limits,
) -> String {
    let mut name = raw.to_owned();
    let mut suffix = 2;
    while names.contains(&name) {
        let base = sanitize(
            Some(raw),
            &format!("animation{index}"),
            limits.name_bytes.saturating_sub(8).max(1),
        );
        name = format!("{base}_{suffix}");
        suffix += 1;
    }
    names.insert(name.clone());
    name
}
impl Sampler {
    pub fn times(self, store: &mut Store<'_>, limits: Limits, what: &str) -> Result<Arc<[f32]>> {
        if store.accessors()[self.input].element() != "SCALAR" {
            return Err(Malformed(format!("{what} input is not scalar")));
        }
        let times = store.floats(self.input, &["SCALAR"], &format!("{what} input"))?;
        if times.first().is_some_and(|n| *n < 0.) || times.windows(2).any(|p| p[1] < p[0]) {
            return Err(Malformed(format!(
                "{what} times are negative or decreasing"
            )));
        }
        if times.len() > limits.keys_per_track.saturating_mul(4) {
            return Err(LimitExceeded(format!("{what} has too many keyframes")));
        }
        Ok(times)
    }
    fn data(
        self,
        store: &mut Store<'_>,
        rotation: bool,
        limits: Limits,
        what: &str,
    ) -> Result<Data> {
        let times = self.times(store, limits, what)?;
        let components = if rotation { 4 } else { 3 };
        let values = store.floats(
            self.output,
            &[if rotation { "VEC4" } else { "VEC3" }],
            &format!("{what} output"),
        )?;
        if times
            .len()
            .checked_mul(components * if self.mode == Mode::Cubic { 3 } else { 1 })
            != Some(values.len())
        {
            return Err(Malformed(format!(
                "{what} output count does not match its input"
            )));
        }
        Ok(Data {
            times,
            values,
            components,
            mode: self.mode,
        })
    }
}
pub(super) fn merge(samplers: &[&Data]) -> Vec<f32> {
    let mut times = Vec::new();
    let mut steps = HashSet::new();
    for s in samplers {
        times.extend_from_slice(&s.times);
        if s.mode == Mode::Step {
            for pair in s.times.windows(2) {
                let gap = pair[1] - pair[0];
                if gap <= 0. {
                    continue;
                }
                let t = pair[1];
                times.push(f32::from_bits(t.to_bits() - 1).min(t - 1e-4f32.min(0.5 * gap)));
                if t - s.times[0] > 1e-6 {
                    steps.insert(t.to_bits());
                }
            }
        }
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut unique = Vec::with_capacity(times.len());
    let mut start = 0.;
    for t in times {
        if unique.is_empty() || t - start > 1e-6 {
            unique.push(t);
            start = t
        } else if steps.contains(&t.to_bits())
            && let Some(last) = unique.last_mut()
        {
            *last = t
        }
    }
    unique
}
pub(super) fn track_times(
    merged: &Arc<[f32]>,
    samplers: &[&Data],
    max: usize,
) -> Result<Arc<[f32]>> {
    let mut times = merged.clone();
    let cubic: Vec<_> = samplers.iter().filter(|s| s.mode == Mode::Cubic).collect();
    if !cubic.is_empty() && merged.len() > 1 {
        let mut dense = Vec::new();
        for pair in merged.windows(2) {
            let mut pieces = 2;
            for s in &cubic {
                pieces = pieces.max(s.pieces(pair[0], pair[1])?)
            }
            for p in 0..pieces {
                dense.push(pair[0] + (pair[1] - pair[0]) * (p as f32 / pieces as f32))
            }
        }
        dense.push(merged[merged.len() - 1]);
        times = dense.into()
    }
    if times.len() > max && max >= 2 {
        let lo = times[0];
        let hi = times[times.len() - 1];
        times = (0..max)
            .map(|i| lo + (hi - lo) * i as f32 / (max - 1) as f32)
            .collect();
    }
    Ok(times)
}
fn slerp(a: V4, b: V4, t: f32) -> V4 {
    let dot = |a: V4, b: V4| {
        let [x, y, z, w] = std::array::from_fn(|i| a[i] * b[i]);
        if cfg!(target_vendor = "apple") {
            (x + z) + (y + w)
        } else {
            x + y + z + w
        }
    };
    let b = if dot(a, b) < 0. { b.map(|v| -v) } else { b };
    let a = normalized(a);
    let mut b = normalized(b);
    if dot(a, b) < 0. {
        b = b.map(|v| -v)
    }
    let angle = 2.
        * length4(std::array::from_fn(|i| a[i] - b[i]))
            .atan2(length4(std::array::from_fn(|i| a[i] + b[i])));
    let sinc = |x: f32| if x == 0. { 1. } else { x.sin() / x };
    let scale = quaternion_reciprocal(sinc(angle));
    let x = sinc((1. - t) * angle) * scale * (1. - t);
    let y = sinc(t * angle) * scale * t;
    let v = std::array::from_fn(|i| x * a[i] + y * b[i]);
    rotation_normalize(v)
}
impl Data {
    fn pieces(&self, start: f32, end: f32) -> Result<usize> {
        let middle = start + (end - start) * 0.5;
        let hi = self.times.partition_point(|&v| v <= middle);
        if hi == 0 || hi == self.times.len() {
            return Ok(1);
        }
        let span = self.times[hi] - self.times[hi - 1];
        let c = self.components;
        let values = &self.values[(hi - 1) * 3 * c..];
        let mut bend = 0f32;
        let mut reach = 0f32;
        for i in 0..c {
            let delta = values[4 * c + i] - values[c + i];
            let leaving = span * values[2 * c + i];
            let arriving = span * values[3 * c + i];
            bend = bend
                .max((6. * delta - 4. * leaving - 2. * arriving).abs())
                .max((6. * delta - 2. * leaving - 4. * arriving).abs());
            reach = reach
                .max(delta.abs())
                .max(leaving.abs())
                .max(arriving.abs())
        }
        if reach <= 0. || !reach.is_finite() || !bend.is_finite() {
            return Ok(1);
        }
        let share = ((end - start) / span).min(1.);
        let pieces = (share * (bend / (0.08 * reach)).sqrt()).ceil();
        if !pieces.is_finite() || pieces > 32. {
            return Err(LimitExceeded(
                "animation subdivision exceeds the read budget".into(),
            ));
        }
        Ok(pieces as usize)
    }
    fn sampled(&self, times: &[f32]) -> Vec<f32> {
        let mut values = Vec::with_capacity(times.len() * self.components);
        for &t in times {
            let mut v = self.sample(t);
            if self.components == 4 {
                v = normalized(v)
            }
            values.extend_from_slice(&v[..self.components])
        }
        values
    }
    fn sample(&self, t: f32) -> V4 {
        let c = self.components;
        let cubic = self.mode == Mode::Cubic;
        let read = |k: usize| {
            let data = &self.values[k * c..];
            [data[0], data[1], data[2], if c == 4 { data[3] } else { 0. }]
        };
        let value = |k| read(if cubic { k * 3 + 1 } else { k });
        let last = self.times.len() - 1;
        if last == 0 || t <= self.times[0] {
            return value(0);
        }
        if t >= self.times[last] {
            return value(last);
        }
        let hi = self.times.partition_point(|&x| x <= t);
        let lo = hi - 1;
        let span = self.times[hi] - self.times[lo];
        let u = if span > 1e-9 {
            ((t - self.times[lo]) / span).clamp(0., 1.)
        } else {
            0.
        };
        let a = value(lo);
        let b = value(hi);
        match self.mode {
            Mode::Step => a,
            Mode::Linear if c == 4 => slerp(a, b, u),
            Mode::Linear => std::array::from_fn(|i| a[i] + u * (b[i] - a[i])),
            Mode::Cubic => {
                let u2 = u * u;
                let u3 = u2 * u;
                let h00 = 2. * u3 - 3. * u2 + 1.;
                let h10 = u3 - 2. * u2 + u;
                let h01 = -2. * u3 + 3. * u2;
                let h11 = u3 - u2;
                let x = read(lo * 3 + 2);
                let y = read(hi * 3);
                std::array::from_fn(|i| {
                    h00 * a[i] + h10 * span * x[i] + h01 * b[i] + h11 * span * y[i]
                })
            }
        }
    }
}
