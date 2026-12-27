#![forbid(unsafe_code)]
use loom_compiler::command::driver;
use std::{
    env, fs,
    io::{self, BufRead},
    path::Path,
};

fn write_symbols(path: &Path, symbols: loom_compiler::DebugSymbols) -> io::Result<()> {
    use io::Write;
    fn number(file: &mut impl Write, n: u32) -> io::Result<()> {
        file.write_all(&n.to_le_bytes())
    }
    fn text(file: &mut impl Write, text: Option<&str>) -> io::Result<()> {
        if let Some(text) = text {
            number(file, text.len() as u32)?;
            file.write_all(text.as_bytes())
        } else {
            number(file, u32::MAX)
        }
    }
    fn site(file: &mut impl Write, site: loom_compiler::SourceSite) -> io::Result<()> {
        text(file, site.file.as_deref())?;
        number(file, site.line)?;
        number(file, site.column)
    }
    let mut file = io::BufWriter::new(fs::File::create(path)?);
    number(&mut file, symbols.calls.len() as u32)?;
    for call in symbols.calls {
        text(&mut file, Some(&call.name))?;
        number(&mut file, call.parent.unwrap_or(-1) as u32)?;
        site(&mut file, call.site)?;
    }
    number(&mut file, symbols.node_sites.len() as u32)?;
    for (index, value) in symbols.node_sites {
        number(&mut file, index as u32)?;
        site(&mut file, value)?;
    }
    number(&mut file, symbols.node_calls.len() as u32)?;
    for (index, parent) in symbols.node_calls {
        number(&mut file, index as u32)?;
        number(&mut file, parent as u32)?;
    }
    file.flush()
}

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

    let mut profile = driver::Profile::load(
        (profile != "-").then(|| Path::new(profile)),
        (modules != "-").then(|| Path::new(modules)),
        None,
        &[],
    )?;
    fs::create_dir(output)?;
    let show_dump = env::var_os("LOOM_DUMP").is_some();
    profile.performance_checks = env::var_os("LOOM_PERFORMANCE_CHECKS").is_some();
    let show_map = env::var_os("LOOM_SOURCE_MAP").is_some();
    for (index, line) in io::stdin().lock().lines().enumerate() {
        let target = output.join(index.to_string());
        let mut map = show_map.then(loom_compiler::SourceMap::new);
        let out = profile.document_with_map(&line?, show_dump, false, trust, rest.is_empty(), map.as_mut())?;
        if let Some(map) = map
            && out.bytes.is_some()
        {
            use std::io::Write;
            let mut file = io::BufWriter::new(fs::File::create(target.with_extension("map"))?);
            for (node, range) in map {
                writeln!(file, "{node} {} {}", range.start, range.end)?;
            }
            file.flush()?;
            let mut functions = io::BufWriter::new(fs::File::create(target.with_extension("functions"))?);
            for (name, function) in out.document_functions {
                use loom_compiler::DocumentFunction;
                match function {
                    DocumentFunction::Pure { index, arity } => writeln!(functions, "{name} pure {index} {arity}")?,
                    DocumentFunction::Action { asynchronous } => writeln!(functions, "{name} action {asynchronous}")?,
                    DocumentFunction::HigherOrder => writeln!(functions, "{name} higherOrder")?,
                }
            }
            functions.flush()?;
            if let Some(symbols) = out.symbols {
                write_symbols(&target.with_extension("symbols"), symbols)?;
            }
        }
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
