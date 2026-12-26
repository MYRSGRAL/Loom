use std::sync::Mutex;

use loom_terrain_particles::{
    rig::{
        Binding, ChainBinding, FootIk, GroundHit, LocalPose, Locomotion, LocomotionFrame, LookAt,
        Playback, PoseFrame, Rig, Spring,
    },
    rig_math::{self, Mat4, Vec3},
};

const MAKE: u32 = 300;
const REBIND: u32 = 301;
const LOCOMOTION: u32 = 302;
const RELEASE: u32 = 303;
const UPDATE_SPRINGS: u32 = 304;
const PREPARE: u32 = 305;
const FINISH: u32 = 306;
const BINDINGS: u32 = 307;
const APPLY: u32 = 308;
const NORMALIZED: u32 = 320;
const FROM_TO: u32 = 321;
const POINT: u32 = 322;
const TRANSLATION: u32 = 323;
const LIMITED: u32 = 324;

const MAX_FEET: usize = 4;
const MAX_CHAINS: usize = 8;
const MAX_LINKS: usize = 11;
const LEG_WORDS: usize = 10;
const POSE_HEADER: usize = 6;
const BINDING_WORDS: usize = 3 + MAX_LINKS * 5;
const NONE: u32 = u32::MAX;

struct Input<'a>(&'a [u32]);

impl Input<'_> {
    fn array<const N: usize>(&mut self) -> Option<[u32; N]> {
        let (part, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*part)
    }

    fn word(&mut self) -> Option<u32> {
        let [word] = self.array()?;
        Some(word)
    }

    fn float(&mut self) -> Option<f32> {
        self.word().map(f32::from_bits)
    }

    fn optional_float(&mut self) -> Option<Option<f32>> {
        let bits = self.word()?;
        Some((bits != NONE).then(|| f32::from_bits(bits)))
    }

    fn floats<const N: usize>(&mut self) -> Option<[f32; N]> {
        Some(self.array::<N>()?.map(f32::from_bits))
    }

    fn flag(&mut self) -> Option<bool> {
        match self.word()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    fn index(&mut self) -> Option<Option<usize>> {
        let word = self.word()?;
        Some((word != NONE).then_some(word as usize))
    }

    fn indices(&mut self, count: usize) -> Option<Vec<usize>> {
        (0..count).map(|_| self.index().flatten()).collect()
    }

    fn matrix(&mut self) -> Option<Mat4> {
        Some([
            self.floats()?,
            self.floats()?,
            self.floats()?,
            self.floats()?,
        ])
    }

    fn pose(&mut self) -> Option<LocalPose> {
        Some(LocalPose {
            translation: self.floats()?,
            rotation: self.floats()?,
            scale: self.floats()?,
        })
    }

    fn spring(&mut self) -> Option<Spring> {
        Some(Spring {
            stiffness: self.float()?,
            damping: self.float()?,
            gravity: self.floats()?,
            scene_wind: self.flag()?,
            wind: self.floats()?,
        })
    }

    fn empty(&self) -> Option<()> {
        self.0.is_empty().then_some(())
    }
}

struct BoundRig {
    rig: Rig,
    animated: Vec<LocalPose>,
    pending_hits: Option<usize>,
}

fn bind<T>(
    input: &[u32],
    work: impl FnOnce(&[Option<usize>], &[LocalPose], Binding<'_>) -> Option<T>,
) -> Option<T> {
    let mut input = Input(input);
    let count = input.word()? as usize;
    let pelvis = input.index()?;
    let root = input.index()?;
    let lean_joint = input.index()?;
    let [feet, look, eyes, chains] = input.array::<4>()?.map(|n| n as usize);
    if count > u16::MAX as usize
        || feet > MAX_FEET
        || look > 4
        || eyes > 2
        || chains > MAX_CHAINS
        || input.0.len() < count * 11 + feet + look + eyes + chains * 12
    {
        return None;
    }
    let mut parent = Vec::with_capacity(count);
    let mut bind = Vec::with_capacity(count);
    for _ in 0..count {
        parent.push(input.index()?);
        bind.push(input.pose()?);
    }
    let feet = input.indices(feet)?;
    let look_joints = input.indices(look)?;
    let eyes = input.indices(eyes)?;
    let chains = (0..chains)
        .map(|_| {
            let count = input.word()? as usize;
            if !(2..=MAX_LINKS + 1).contains(&count) {
                return None;
            }
            Some((input.indices(count)?, input.spring()?))
        })
        .collect::<Option<Vec<_>>>()?;
    input.empty()?;
    let chains: Vec<_> = chains
        .iter()
        .map(|(joints, spring)| ChainBinding {
            joints,
            spring: *spring,
        })
        .collect();
    let binding = Binding {
        pelvis,
        root,
        lean_joint,
        feet: &feet,
        look_joints: &look_joints,
        eyes: &eyes,
        chains: &chains,
    };
    work(&parent, &bind, binding)
}

pub(crate) fn make(op: u32, input: &[u32]) -> crate::LoomBridgeAnswer {
    crate::keep(
        |_| 0,
        || {
            if op != MAKE {
                return None;
            }
            let rig = bind(input, |parent, pose, binding| {
                Rig::new(parent, pose, binding).ok()
            })?;
            Some(Mutex::new(BoundRig {
                rig,
                animated: Vec::new(),
                pending_hits: None,
            }))
        },
    )
}

pub(crate) fn object_fill(id: u64, op: u32, input: &[u32], output: &mut [u32]) -> bool {
    (|| {
        let object = crate::find::<Mutex<BoundRig>>(id)?;
        let mut object = object.lock().ok()?;
        object.fill(op, input, output)
    })()
    .is_some()
}

impl BoundRig {
    fn fill(&mut self, op: u32, words: &[u32], output: &mut [u32]) -> Option<()> {
        let mut input = Input(words);
        match op {
            REBIND if output.is_empty() => {
                bind(words, |parent, pose, binding| {
                    self.rig.rebind(parent, pose, binding).ok()
                })?;
                self.pending_hits = None;
                Some(())
            }
            LOCOMOTION if output.len() == 12 => self.locomotion(input, output),
            RELEASE => {
                let output: &mut [u32; 3] = output.try_into().ok()?;
                let speed = input.optional_float()?;
                input.empty()?;
                *output = playback_words(self.rig.release_locomotion(speed).ok()?);
                Some(())
            }
            UPDATE_SPRINGS if output.is_empty() && words.len() <= MAX_CHAINS * 9 => {
                let springs = (0..words.len() / 9)
                    .map(|_| input.spring())
                    .collect::<Option<Vec<_>>>()?;
                input.empty()?;
                self.rig.update_springs(&springs).ok()
            }
            BINDINGS if words.is_empty() => self.bindings(output),
            PREPARE if output.len() == 1 + MAX_FEET * 4 => {
                self.prepare(input)?;
                output.fill(0);
                for query in self.rig.ground_queries() {
                    let offset = 1 + output[0] as usize * 4;
                    output[offset..offset + 4].copy_from_slice(
                        &[query.x, query.z, query.top, query.bottom].map(f32::to_bits),
                    );
                    output[0] += 1;
                }
                self.pending_hits = Some(output[0] as usize);
                Some(())
            }
            FINISH if output.len() == self.pose_output_count() => self.finish(input, output),
            APPLY if output.len() == self.pose_output_count() => {
                self.prepare(input)?;
                self.pending_hits = None;
                self.rig.finish_allowing_skipped_foot_ik(None).ok()?;
                self.write_pose(output);
                Some(())
            }
            _ => None,
        }
    }

    fn locomotion(&mut self, mut input: Input<'_>, output: &mut [u32]) -> Option<()> {
        let enabled = input.flag()?;
        let config = Locomotion {
            walk_speed: input.float()?,
            run_speed: input.float()?,
            lean: input.float()?,
            face: input.flag()?,
            turn: input.float()?,
        };
        let frame = LocomotionFrame {
            position: input.floats()?,
            instance: input.matrix()?,
            dt: input.float()?,
            managed: input.flag()?,
            playback_speed: input.optional_float()?,
            walk_duration: input.optional_float()?,
            run_duration: input.optional_float()?,
            idle_available: input.flag()?,
        };
        input.empty()?;
        let playback = self
            .rig
            .step_locomotion_with_frame_interval(enabled.then_some(config), frame)
            .ok()?;
        let state = self.rig.locomotion();
        output[0..3].copy_from_slice(&playback_words(playback));
        output[3..6].copy_from_slice(&state.velocity().map(f32::to_bits));
        output[6] = state.speed().to_bits();
        output[7] = u32::from(state.moving());
        output[8] = state.heading().to_bits();
        output[9] = state.yaw_offset().to_bits();
        output[10..12].copy_from_slice(&state.lean().map(f32::to_bits));
        Some(())
    }

    fn bindings(&self, output: &mut [u32]) -> Option<()> {
        if output.len() != 1 + MAX_CHAINS * BINDING_WORDS {
            return None;
        }
        output.fill(0);
        output[0] = self.rig.spring_bindings().len() as u32;
        for (binding, words) in self
            .rig
            .spring_bindings()
            .zip(output[1..].as_chunks_mut::<BINDING_WORDS>().0.iter_mut())
        {
            words[0] = binding.source as u32;
            words[1] = binding.links().len() as u32;
            words[2] = binding.end as u32;
            for ((joint, axis, length), link) in binding
                .links()
                .zip(words[3..].as_chunks_mut::<5>().0.iter_mut())
            {
                link[0] = joint as u32;
                link[1..4].copy_from_slice(&axis.map(f32::to_bits));
                link[4] = length.to_bits();
            }
        }
        Some(())
    }

    fn prepare(&mut self, mut input: Input<'_>) -> Option<()> {
        let instance = input.matrix()?;
        let dt = input.float()?;
        let time = input.float()?;
        let scene_wind = input.floats()?;
        let has_target = input.flag()?;
        let target = input.floats()?;
        let has_feet = input.flag()?;
        let foot_ik = FootIk {
            weight: input.float()?,
            max_step: input.float()?,
            align: input.flag()?,
            track_contact: input.flag()?,
            tilt: input.float()?,
        };
        let has_look = input.flag()?;
        let look = LookAt {
            weight: input.float()?,
            smoothing: input.float()?,
            limits: input.floats()?,
        };
        let count = self.rig.local_pose().len();
        if input.0.len() != count * 10 {
            return None;
        }
        self.animated.clear();
        for _ in 0..count {
            self.animated.push(input.pose()?);
        }
        let frame = PoseFrame {
            instance,
            dt,
            time,
            scene_wind,
            look_target: has_target.then_some(target),
            foot_ik: has_feet.then_some(foot_ik),
            look: has_look.then_some(look),
        };
        self.rig.prepare(&self.animated, frame).ok()
    }

    fn pose_output_count(&self) -> usize {
        POSE_HEADER
            + MAX_FEET * LEG_WORDS
            + self.rig.local_pose().len() * 7
            + self
                .rig
                .spring_bindings()
                .map(|chain| 4 + chain.links().len() * 6)
                .sum::<usize>()
    }

    fn finish(&mut self, mut input: Input<'_>, output: &mut [u32]) -> Option<()> {
        let count = self.pending_hits?;
        if input.0.len() != count * 5 {
            return None;
        }
        let mut hits = [None; MAX_FEET];
        for hit in &mut hits[..count] {
            let present = input.flag()?;
            let height = input.float()?;
            let normal = input.floats()?;
            *hit = present.then_some(GroundHit { height, normal });
        }
        self.pending_hits = None;
        let mut hits = hits.into_iter().take(count);
        self.rig
            .finish_allowing_skipped_foot_ik(Some(&mut |_| hits.next().flatten()))
            .ok()?;
        self.write_pose(output);
        Some(())
    }

    fn write_pose(&self, output: &mut [u32]) {
        let (header, output) = output.split_at_mut(POSE_HEADER);
        let look = self.rig.look();
        header[0] = u32::from(self.rig.active());
        header[1..].copy_from_slice(
            &[
                self.rig.pelvis_offset(),
                look.yaw,
                look.pitch,
                look.weight,
                self.rig.spring_clock(),
            ]
            .map(f32::to_bits),
        );
        let (legs, output) = output.split_at_mut(MAX_FEET * LEG_WORDS);
        legs.fill(0);
        for ((state, details), words) in self
            .rig
            .legs()
            .zip(self.rig.leg_details())
            .zip(legs.as_chunks_mut::<LEG_WORDS>().0.iter_mut())
        {
            words[0] = state.offset.to_bits();
            words[1..4].copy_from_slice(&state.normal.map(f32::to_bits));
            words[4] = details.ankle.to_bits();
            words[5] = u32::from(state.contact);
            words[6] = u32::from(details.settled);
            if let Some(landed) = state.landed {
                words[7..10].copy_from_slice(&landed.map(f32::to_bits));
            } else {
                words[7] = NONE;
            }
        }
        let (locals, mut output) = output.split_at_mut(self.rig.local_pose().len() * 7);
        for (pose, words) in self
            .rig
            .local_pose()
            .iter()
            .zip(locals.as_chunks_mut::<7>().0.iter_mut())
        {
            words[..3].copy_from_slice(&pose.translation.map(f32::to_bits));
            words[3..].copy_from_slice(&pose.rotation.map(f32::to_bits));
        }
        for (binding, (root, state)) in self.rig.spring_bindings().zip(self.rig.springs()) {
            let (words, rest) = output.split_at_mut(4 + binding.links().len() * 6);
            words.fill(0);
            words[..3].copy_from_slice(&root.map(f32::to_bits));
            words[3] = state.len() as u32;
            for (link, words) in state
                .iter()
                .zip(words[4..].as_chunks_mut::<6>().0.iter_mut())
            {
                words[..3].copy_from_slice(&link.tail.map(f32::to_bits));
                words[3..].copy_from_slice(&link.previous.map(f32::to_bits));
            }
            output = rest;
        }
    }
}

fn playback_words(playback: Playback) -> [u32; 3] {
    match playback {
        Playback::Keep => [0, 0, 0],
        Playback::Release { speed } => [1, speed.to_bits(), 0],
        Playback::Idle { use_clip, speed } => [2, speed.to_bits(), u32::from(use_clip)],
        Playback::Move { run_weight, speed } => [3, speed.to_bits(), run_weight.to_bits()],
    }
}

pub(crate) fn fill(op: u32, input: &[u32], samples: &[f32], output: &mut [u32]) -> bool {
    if !samples.is_empty() {
        return false;
    }
    let mut input = Input(input);
    fn write<const N: usize>(output: &mut [u32], values: [f32; N]) -> Option<()> {
        let output: &mut [u32; N] = output.try_into().ok()?;
        *output = values.map(f32::to_bits);
        Some(())
    }
    let result = (|| match op {
        NORMALIZED | FROM_TO => {
            let a: Vec3 = input.floats()?;
            let b: Vec3 = input.floats()?;
            input.empty()?;
            if op == NORMALIZED {
                write(output, rig_math::normalized(a, b))
            } else {
                write(output, rig_math::from_to(a, b))
            }
        }
        POINT => {
            let matrix = input.matrix()?;
            let point = input.floats()?;
            input.empty()?;
            write(output, rig_math::point(matrix, point))
        }
        LIMITED => {
            let quat = input.floats()?;
            let max_angle = input.float()?;
            input.empty()?;
            write(output, rig_math::limited(quat, max_angle))
        }
        TRANSLATION => {
            let matrix = input.matrix()?;
            input.empty()?;
            write(output, rig_math::translation(matrix))
        }
        _ => None,
    })();
    result.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PARENTS: [Option<usize>; 5] = [None, Some(0), Some(1), Some(2), Some(1)];
    const OFFSETS: [Vec3; 5] = [
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, -0.5, 0.15],
        [0.0, -0.5, -0.15],
        [0.0, 0.1, 0.25],
    ];

    fn poses() -> [LocalPose; 5] {
        OFFSETS.map(|translation| LocalPose {
            translation,
            ..LocalPose::default()
        })
    }

    fn append_pose(words: &mut Vec<u32>, pose: LocalPose) {
        words.extend(pose.translation.map(f32::to_bits));
        words.extend(pose.rotation.map(f32::to_bits));
        words.extend(pose.scale.map(f32::to_bits));
    }

    fn binding() -> Vec<u32> {
        let mut words = vec![5, 0, 0, 1, 1, 1, 0, 1];
        for (parent, pose) in PARENTS.into_iter().zip(poses()) {
            words.push(parent.map_or(NONE, |p| p as u32));
            append_pose(&mut words, pose);
        }
        words.extend([3, 1, 2, 1, 4]);
        let spring = Spring::default();
        words.extend([spring.stiffness, spring.damping].map(f32::to_bits));
        words.extend(spring.gravity.map(f32::to_bits));
        words.push(0);
        words.extend(spring.wind.map(f32::to_bits));
        words
    }

    fn frame_words(frame: PoseFrame) -> Vec<u32> {
        let mut words: Vec<_> = frame
            .instance
            .into_iter()
            .flatten()
            .map(f32::to_bits)
            .collect();
        words.extend([frame.dt, frame.time].map(f32::to_bits));
        words.extend(frame.scene_wind.map(f32::to_bits));
        words.push(1);
        words.extend(frame.look_target.unwrap().map(f32::to_bits));
        words.push(u32::from(frame.foot_ik.is_some()));
        let ik = frame.foot_ik.unwrap_or_default();
        words.extend([ik.weight, ik.max_step].map(f32::to_bits));
        words.extend([
            u32::from(ik.align),
            u32::from(ik.track_contact),
            ik.tilt.to_bits(),
        ]);
        words.push(1);
        let look = frame.look.unwrap();
        words.extend(
            [look.weight, look.smoothing, look.limits[0], look.limits[1]].map(f32::to_bits),
        );
        for pose in poses() {
            append_pose(&mut words, pose);
        }
        words
    }

    #[test]
    fn sampled_rig_frames_match_native_solver() {
        let input = binding();
        let first = make(MAKE, &input).id;
        let second = make(MAKE, &input).id;
        assert_ne!(first, 0);
        assert_ne!(second, 0);
        let mut native = Rig::new(
            &PARENTS,
            &poses(),
            Binding {
                pelvis: Some(0),
                root: Some(0),
                lean_joint: Some(1),
                feet: &[3],
                look_joints: &[1],
                chains: &[ChainBinding {
                    joints: &[1, 4],
                    spring: Spring::default(),
                }],
                ..Binding::default()
            },
        )
        .unwrap();
        let mut time = 0.0;
        for (index, dt) in [0.0, 1.0 / 60.0, 0.0, 0.1, 0.8, 1.0 / 60.0]
            .into_iter()
            .enumerate()
        {
            time += dt;
            let mut instance = rig_math::IDENTITY_MATRIX;
            instance[3][0] = time;
            let frame = PoseFrame {
                instance,
                dt,
                time,
                foot_ik: Some(FootIk::default()),
                look: Some(LookAt::default()),
                look_target: Some([1.25, 0.75, 2.0]),
                ..PoseFrame::default()
            };
            let ground = |query: loom_terrain_particles::rig::GroundQuery| {
                (index != 2).then_some(GroundHit {
                    height: 0.08 + query.x * 0.2,
                    normal: [-0.2, 1.0, 0.0],
                })
            };
            let mut native_query = None;
            let mut probe = |query| {
                native_query = Some(query);
                ground(query)
            };
            if index == 3 {
                native.apply(&poses(), frame, None).unwrap();
            } else {
                native.apply(&poses(), frame, Some(&mut probe)).unwrap();
            }
            let words = frame_words(frame);
            let mut frames = Vec::new();
            for id in [first, second] {
                let mut output = vec![0; POSE_HEADER + MAX_FEET * LEG_WORDS + 5 * 7 + 4 + 6];
                if let Some(query) = native_query {
                    let mut queries = [0; 17];
                    assert!(object_fill(id, PREPARE, &words, &mut queries));
                    assert_eq!(queries[0], 1);
                    assert_eq!(
                        queries[1..5],
                        [query.x, query.z, query.top, query.bottom].map(f32::to_bits)
                    );
                    let mut hit_words = [0; 5];
                    if let Some(hit) = ground(query) {
                        hit_words[0] = 1;
                        hit_words[1] = hit.height.to_bits();
                        hit_words[2..].copy_from_slice(&hit.normal.map(f32::to_bits));
                    }
                    assert!(!object_fill(id, FINISH, &hit_words[..4], &mut output));
                    assert!(object_fill(id, FINISH, &hit_words, &mut output));
                    assert!(!object_fill(id, FINISH, &hit_words, &mut output));
                } else {
                    assert!(object_fill(id, APPLY, &words, &mut output));
                }
                let locals = POSE_HEADER + MAX_FEET * LEG_WORDS;
                for (pose, words) in native
                    .local_pose()
                    .iter()
                    .zip(output[locals..locals + 35].as_chunks::<7>().0.iter())
                {
                    assert_eq!(words[..3], pose.translation.map(f32::to_bits));
                    assert_eq!(words[3..], pose.rotation.map(f32::to_bits));
                }
                assert_eq!(output[0], u32::from(native.active()));
                frames.push(output);
            }
            assert_eq!(frames[0], frames[1]);
        }
        assert!(crate::free(first));
        assert!(crate::free(second));
    }

    #[test]
    fn rig_rebind_rejects_bad_topology_and_preserves_the_previous_binding() {
        let input = binding();
        let id = make(MAKE, &input).id;
        assert_ne!(id, 0);
        let mut broken = input.clone();
        broken[8] = 0;
        assert!(!object_fill(id, REBIND, &broken, &mut []));
        let mut bindings = [0; 1 + MAX_CHAINS * BINDING_WORDS];
        assert!(object_fill(id, BINDINGS, &[], &mut bindings));
        assert_eq!(&bindings[..5], &[1, 0, 1, 4, 1]);
        assert!(object_fill(id, REBIND, &input, &mut []));
        assert!(crate::free(id));
    }

    #[test]
    fn singular_rig_foot_ik_preserves_look_and_spring_results() {
        let sampled = make(MAKE, &binding()).id;
        let no_feet = make(MAKE, &binding()).id;
        let mut instance = rig_math::IDENTITY_MATRIX;
        instance[0][0] = 0.0;
        let mut frame = PoseFrame {
            instance,
            dt: 1.0 / 60.0,
            foot_ik: Some(FootIk::default()),
            look: Some(LookAt::default()),
            look_target: Some([1.25, 0.75, 2.0]),
            ..PoseFrame::default()
        };
        let mut queries = [0; 1 + MAX_FEET * 4];
        assert!(object_fill(
            sampled,
            PREPARE,
            &frame_words(frame),
            &mut queries
        ));
        assert_eq!(queries[0], 1);
        let hit = [1, 0.2_f32.to_bits(), 0, 1.0_f32.to_bits(), 0];
        let mut actual = [0; POSE_HEADER + MAX_FEET * LEG_WORDS + 5 * 7 + 4 + 6];
        assert!(object_fill(sampled, FINISH, &hit, &mut actual));

        frame.foot_ik = None;
        let mut expected = [0; POSE_HEADER + MAX_FEET * LEG_WORDS + 5 * 7 + 4 + 6];
        assert!(object_fill(
            no_feet,
            APPLY,
            &frame_words(frame),
            &mut expected
        ));
        assert_eq!(actual, expected);
        assert_eq!(actual[4], 1.0_f32.to_bits());
        assert_eq!(actual[POSE_HEADER + MAX_FEET * LEG_WORDS + 5 * 7 + 3], 1);
        assert!(crate::free(sampled));
        assert!(crate::free(no_feet));
    }

    #[test]
    fn walk_only_rig_measures_motion_over_the_previous_frame_interval() {
        let frame_step = 1.0 / 60.0;
        for (long_step, expected_speed) in [
            (2.0, 3.0 * rig_math::approach(frame_step, 10.0)),
            (f32::MAX, 0.0),
        ] {
            let id = make(MAKE, &binding()).id;
            let mut output = [0; 12];
            for (x, dt) in [
                (0.0, frame_step),
                (0.0, frame_step),
                (6.0, long_step),
                (6.0, frame_step),
            ] {
                let mut words = vec![
                    1,
                    1.2_f32.to_bits(),
                    2.8_f32.to_bits(),
                    1.0_f32.to_bits(),
                    0,
                    10.0_f32.to_bits(),
                ];
                words.extend([x, 0.0, 0.0].map(f32::to_bits));
                words.extend(
                    rig_math::IDENTITY_MATRIX
                        .into_iter()
                        .flatten()
                        .map(f32::to_bits),
                );
                words.extend([dt.to_bits(), 1, NONE, 1.0_f32.to_bits(), NONE, 0]);
                assert!(object_fill(id, LOCOMOTION, &words, &mut output));
            }
            assert_eq!(output[6], expected_speed.to_bits());
            assert_eq!(output[0], if long_step == 2.0 { 3 } else { 2 });
            assert_eq!(output[2], 0);
            assert!(crate::free(id));
        }
    }
}
