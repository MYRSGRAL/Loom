#![forbid(unsafe_code)]

mod particles;
mod primitives;
mod rig;
mod rules;
mod terrain;

use loom_terrain_particles::Mesh;
use std::io::{self, BufWriter, Write};
use std::process::ExitCode;

const DOMAINS: [&str; 6] = [
    "smoke",
    "terrain",
    "primitives",
    "particles",
    "rules",
    "rig",
];

struct CompareWriter<W> {
    output: W,
    domain: &'static str,
    fields: usize,
}

impl<W: Write> CompareWriter<W> {
    fn words(
        &mut self,
        name: &str,
        values: impl IntoIterator<Item = u32, IntoIter: ExactSizeIterator>,
    ) -> io::Result<()> {
        let label = format!("{}.{name}", self.domain);
        let values = values.into_iter();
        let length = u16::try_from(label.len())
            .ok()
            .filter(|_| !name.is_empty())
            .ok_or_else(|| io::Error::other("недопустимое имя поля"))?;
        let count =
            u32::try_from(values.len()).map_err(|_| io::Error::other("слишком много значений"))?;
        self.output.write_all(&length.to_le_bytes())?;
        self.output.write_all(&count.to_le_bytes())?;
        self.output.write_all(label.as_bytes())?;
        for value in values {
            self.output.write_all(&value.to_le_bytes())?;
        }
        self.fields += 1;
        Ok(())
    }

    fn word(&mut self, name: &str, value: u32) -> io::Result<()> {
        self.words(name, [value])
    }

    fn floats(
        &mut self,
        name: &str,
        values: impl IntoIterator<Item = f32, IntoIter: ExactSizeIterator>,
    ) -> io::Result<()> {
        self.words(name, values.into_iter().map(f32::to_bits))
    }

    fn mesh(&mut self, name: &str, mesh: &Mesh) -> io::Result<()> {
        for (axis, component) in ["x", "y", "z"].into_iter().enumerate() {
            self.floats(
                &format!("{name}.vertices.{component}"),
                mesh.vertices.iter().map(|vertex| vertex.position[axis]),
            )?;
        }
        self.words(
            &format!("{name}.vertices.normal"),
            mesh.vertices.iter().map(|vertex| vertex.normal),
        )?;
        self.words(
            &format!("{name}.vertices.color"),
            mesh.vertices.iter().map(|vertex| vertex.color),
        )?;
        self.words(&format!("{name}.indices"), mesh.indices.iter().copied())?;
        self.floats(&format!("{name}.lo"), mesh.lo)?;
        self.floats(&format!("{name}.hi"), mesh.hi)
    }
}

struct CompareRng(u32);

impl CompareRng {
    fn next_u32(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    fn unit_f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16_777_216.0)
    }
}

fn smoke(writer: &mut CompareWriter<impl Write>, rng: &mut CompareRng) -> io::Result<()> {
    let mut plane = Mesh::default();
    plane
        .quad(
            [
                [-0.5, 0.0, 0.5],
                [0.5, 0.0, 0.5],
                [0.5, 0.0, -0.5],
                [-0.5, 0.0, -0.5],
            ],
            [0.0, 1.0, 0.0],
            [0xffff_ffff; 4],
            false,
        )
        .map_err(io::Error::other)?;
    plane.compute_bounds();
    writer.mesh("plane", &plane)?;
    writer.word("plane.triangles", plane.triangles() as u32)?;
    writer.word("plane.valid", u32::from(plane.is_valid_for_upload()))?;
    let mut signed_zeros = Mesh::default();
    signed_zeros
        .quad(
            [
                [-0.0, 0.0, 0.5],
                [0.0, -0.0, 0.5],
                [-0.0, 0.0, -0.5],
                [0.0, -0.0, -0.5],
            ],
            [0.5, -0.5, -1.5],
            [10, 20, 30, 40],
            true,
        )
        .map_err(io::Error::other)?;
    signed_zeros.compute_bounds();
    writer.mesh("signed-zeros", &signed_zeros)?;
    writer.words(
        "rng.words",
        std::array::from_fn::<_, 4, _>(|_| rng.next_u32()),
    )?;
    writer.floats(
        "rng.floats",
        std::array::from_fn::<_, 4, _>(|_| rng.unit_f32()),
    )
}

fn run() -> io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let domains = match args.as_slice() {
        [] => DOMAINS.as_slice(),
        [option, domain] if option == "--domain" => DOMAINS
            .iter()
            .position(|candidate| candidate == domain)
            .map(|index| &DOMAINS[index..=index])
            .ok_or_else(|| io::Error::other(format!("неизвестный домен {domain}")))?,
        _ => return Err(io::Error::other("использование: compare [--domain ДОМЕН]")),
    };
    let mut writer = CompareWriter {
        output: BufWriter::new(io::stdout().lock()),
        domain: "",
        fields: 0,
    };
    writer.output.write_all(b"LTP1")?;
    for &domain in domains {
        let mut rng = CompareRng(0xfa41_8e39);
        writer.domain = domain;
        let before = writer.fields;
        match domain {
            "smoke" => smoke(&mut writer, &mut rng),
            "terrain" => terrain::write(&mut writer, &mut rng),
            "primitives" => primitives::write(&mut writer, &mut rng),
            "particles" => particles::write(&mut writer, &mut rng),
            "rules" => rules::write(&mut writer, &mut rng),
            "rig" => rig::write(&mut writer, &mut rng),
            _ => unreachable!(),
        }?;
        if writer.fields == before {
            return Err(io::Error::other(format!("нет полей для домена {domain}")));
        }
    }
    writer.output.write_all(&[0; 6])?;
    writer.output.flush()
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
