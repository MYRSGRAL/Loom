#![forbid(unsafe_code)]
mod driver;
use std::{
    env, fs,
    io::{self, BufRead},
    path::Path,
};

fn run() -> Result<u8, Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [output, profile, modules, rest @ ..] = &args[..] else {
        return Err("usage: loom-compile <new-output-dir> <profile-dir|-> <telegram-modules-dir|-> [--document app|user|untrusted] < paths.txt".into());
    };
    let trust = match rest {
        [] => loom_compiler::Trust::App,
        [flag, name] if flag == "--document" && name == "app" => loom_compiler::Trust::App,
        [flag, name] if flag == "--document" && name == "user" => loom_compiler::Trust::User,
        [flag, name] if flag == "--document" && name == "untrusted" => loom_compiler::Trust::Untrusted,
        _ => return Err("expected a trust level of app, user or untrusted".into()),
    };
    let output = Path::new(output);

    let profile = driver::Profile::load(
        (profile != "-").then(|| Path::new(profile)),
        (modules != "-").then(|| Path::new(modules)),
        None,
        &[],
    )?;
    fs::create_dir(output)?;
    let show_dump = env::var_os("LOOM_DUMP").is_some();
    for (index, line) in io::stdin().lock().lines().enumerate() {
        let target = output.join(index.to_string());
        let out = profile.document(&line?, show_dump, false, trust, rest.is_empty())?;
        if let Some(bytes) = out.bytes {
            fs::write(target.with_extension("loomb"), bytes)?;
        }
        fs::write(target.with_extension("stdout"), out.stdout)?;
        fs::write(target.with_extension("stderr"), out.stderr)?;
        fs::write(target.with_extension("status"), out.status.to_string())?;
    }
    Ok(0)
}
fn main() -> std::process::ExitCode {
    driver::start(run)
}
