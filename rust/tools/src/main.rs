#![forbid(unsafe_code)]

mod check_command;

use std::{
    env, fs,
    io::{self, Write},
    process::ExitCode,
};

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.get(1).is_some_and(|s| s == "--drive") {
        use loom_tools::arguments::{Arguments, OPTIONS};
        let result = (|| {
            let mut options = OPTIONS.to_vec();
            options.extend(["--scale", "--scenario", "--strings", "--theme", "--icons"]);
            let parsed = Arguments::parse("drive", &args, &options, &["--drive"])?;
            parsed.require("drive", 1..=1)?;
            let mut setup = parsed.environment()?;
            if let Some(file) = parsed.values.get("--strings") {
                setup.env.strings = loom_tools::runner::strings::load(std::path::Path::new(file))?;
            }
            let file = std::path::Path::new(parsed.words[0])
                .canonicalize()
                .map_err(|e| e.to_string())?;
            loom_tools::runner::drive::serve(
                &file,
                &setup.env,
                parsed
                    .values
                    .get("--scenario")
                    .copied()
                    .unwrap_or("default"),
                io::stdin().lock(),
                io::stdout().lock(),
            )
        })();
        return match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    match args.as_slice() {
        [cmd, args @ ..] if cmd == "drive" => match loom_tools::runner::drive::command(args) {
            Ok(report) => {
                println!("{report}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::from(2)
            }
        },
        [cmd, args @ ..] if cmd == "test" => {
            use loom_tools::{
                arguments::{Arguments, OPTIONS},
                docs::quote,
                runner,
            };
            let json = args.iter().any(|s| s == "--json");
            let result = (|| {
                let mut options = OPTIONS.to_vec();
                options.extend(["--filter", "--scenario"]);
                let parsed = Arguments::parse("test", args, &options, &[])?;
                parsed.require("test", 1..=1)?;
                let configured = parsed.runtime_environment()?;
                let path =
                    loom_tools::files::screen(configured.root.as_deref(), parsed.words[0])
                        .ok_or_else(|| format!("screen or path not found: {}", parsed.words[0]))?;
                runner::run(
                    &path,
                    &configured.env,
                    parsed.values.get("--filter").copied(),
                    parsed.values.get("--scenario").copied(),
                )
            })();
            match result {
                Ok(report) => {
                    println!(
                        "{}",
                        if json {
                            report.json()
                        } else {
                            report.summary()
                        }
                    );
                    if report.failed() == 0 {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::FAILURE
                    }
                }
                Err(error) => {
                    if json {
                        println!("{{\"error\":{},\"ok\":false}}", quote(&error))
                    } else {
                        eprintln!("{error}")
                    }
                    ExitCode::FAILURE
                }
            }
        }
        [cmd, args @ ..] if cmd == "skin-check" => {
            let Some(opts) = loom_tools::skin::Options::parse(args) else {
                eprintln!("{}", loom_tools::skin::USAGE);
                return ExitCode::from(2);
            };
            let (success, message) = opts.run();
            println!("{message}");
            if success {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        [cmd, args @ ..] if cmd == "mcp" => {
            let name = match args {
                [] => None,
                [flag, name] if flag == "--name" => Some(name.clone()),
                _ => {
                    eprintln!("Usage: loom mcp [--name <name>]");
                    return ExitCode::FAILURE;
                }
            };
            let mut server = loom_tools::mcp::Server::new(name, |_, _, _| {
                Err(loom_tools::mcp::client::UNAVAILABLE.into())
            });
            match server.serve(io::stdin().lock(), io::stdout().lock()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        [cmd, args @ ..] if cmd == "lsp" => {
            use loom_tools::{
                arguments::{Arguments, OPTIONS},
                lsp::server::Server,
            };
            let configured = (|| {
                let parsed = Arguments::parse("lsp", args, OPTIONS, &["--stdio"])?;
                parsed.require("lsp", 0..=0)?;
                parsed.environment()
            })();
            let mut server = Server::default();
            match configured {
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(2);
                }
                Ok(config) => {
                    server.environment = config.env;
                    if let Some((Some(path), source)) = config.prelude {
                        server.bind_prelude(source, &path)
                    }
                }
            }
            ExitCode::from(
                loom_tools::lsp::stream::serve(io::stdin(), io::stdout().lock(), server)
                    .unwrap_or(1),
            )
        }

        [cmd, args @ ..] if cmd == "check" => check_command::run(args),
        [cmd, args @ ..] if cmd == "docs" => {
            use loom_tools::docs::{lookup, quote, topics};
            let json = args.iter().any(|s| s == "--json");
            let topic = args
                .iter()
                .filter(|s| *s != "--json")
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" ");
            if topic.is_empty() {
                let topics = topics();
                if json {
                    println!(
                        "{{\"ok\":true,\"topics\":[{}]}}",
                        topics
                            .iter()
                            .map(|t| quote(t))
                            .collect::<Vec<_>>()
                            .join(",")
                    );
                } else {
                    println!("topics: {}", topics.join(", "));
                }
                return ExitCode::SUCCESS;
            }
            if let Some(text) = lookup(&topic, cfg!(target_os = "macos") && !json) {
                if json {
                    println!(
                        "{{\"ok\":true,\"text\":{},\"topic\":{}}}",
                        quote(&text),
                        quote(&topic)
                    );
                } else {
                    print!("{text}");
                    if !text.is_empty() && !text.ends_with('\n') {
                        println!();
                    }
                }
                ExitCode::SUCCESS
            } else {
                let error = format!(
                    "nothing named {topic} in the docs; \"search {topic}\" finds lines that mention it. Topics: {}; also a view, modifier or function name, \"<topic> <heading>\" or \"search <words>\"",
                    topics().join(", ")
                );
                if json {
                    println!("{{\"error\":{},\"ok\":false}}", quote(&error));
                } else {
                    eprintln!("{error}");
                }
                ExitCode::FAILURE
            }
        }
        [cmd, path] if cmd == "fmt" => match fs::read_to_string(path).and_then(|source| {
            io::stdout().lock().write_all(
                loom_tools::formatter::format(&source, "    ", 1)
                    .0
                    .as_bytes(),
            )
        }) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{path}: {error}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: loom-tools fmt <file>");
            ExitCode::from(2)
        }
    }
}
