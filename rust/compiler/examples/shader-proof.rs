#![forbid(unsafe_code)]
use loom_compiler::{Options, Trust, compile, libraries::Libraries, shader};
use std::{
    env, fs,
    io::{self, BufRead},
    path::Path,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = env::args_os().nth(1).ok_or("missing output directory")?;
    let libs = Libraries::standard();
    let options = Options {
        trust: Trust::App,
        prelude: None,
        libraries: &libs,
        resolver: None,
        source_id: None,
        lints: false,
        pixels: false,
    };
    let mut doc = compile("Text(\"x\")", &options).map_err(|e| e.to_string())?.document;
    for path in io::stdin().lock().lines() {
        let path = path?;
        let name = Path::new(&path).file_stem().and_then(|s| s.to_str()).ok_or("bad shader path")?;
        let target = Path::new(&out).join(name);
        let text = fs::read_to_string(&path)?;
        match shader::compile(&text, name) {
            Ok(program) => {
                doc.meta.set("program", shader::program_value(&program)?);
                fs::write(target.with_extension("loomb"), doc.encoded()?)?;
            }
            Err(error) => fs::write(
                target.with_extension("error"),
                format!("{}:{}: {}", error.loc.line, error.loc.column, error.message),
            )?,
        }
    }
    Ok(())
}
