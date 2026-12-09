//! thencee: pull and share project context from the command line.

mod api;
mod apply;
mod args;
mod commands;
mod config;
mod credentials;
mod desktop;
mod error;
mod files;
mod git;
mod layout;
mod memory;
mod paths;
mod resources;
mod snapshot;
mod sources;
#[cfg(test)]
mod testing;

use args::Command;
use commands::Output;
use error::Error;
use serde_json::{json, Value};
use std::io::Write;

fn main() {
    let words: Vec<_> = std::env::args_os().skip(1).collect();
    let json = words.iter().any(|word| word == "--json");
    let code = match args::parse(words).and_then(|args| run(args.command)) {
        Ok(output) => print(output, json),
        Err(error) => fail(error, json),
    };
    std::process::exit(code);
}

fn run(command: Command) -> error::Result<Output> {
    match command {
        Command::Help(topic) => Ok(Output::new(
            args::help(topic.as_deref()),
            json!({"usage":args::help(topic.as_deref())}),
        )),
        Command::Version => Ok(Output::new(
            format!("thencee {}\n", env!("CARGO_PKG_VERSION")),
            json!({"version":env!("CARGO_PKG_VERSION")}),
        )),
        Command::Login {
            ticket,
            server,
            label,
            replace,
        } => commands::login(ticket, server, label, replace),
        Command::Logout => commands::logout(),
        Command::Status => commands::status(),
        Command::Link { project } => commands::link(project),
        Command::Pull => commands::pull(),
        Command::Share { path, project } => commands::share(path, project),
    }
}

fn print(output: Output, json: bool) -> i32 {
    let mut stdout = std::io::stdout().lock();
    let written = if json {
        let mut value = output.json;
        if let Value::Object(fields) = &mut value {
            fields.insert("ok".into(), json!(output.code == 0));
        }
        writeln!(stdout, "{value}")
    } else {
        write!(stdout, "{}", output.text)
    };
    // A closed pipe (`thencee status | head`) isn't worth a panic.
    let _ = written.and_then(|()| stdout.flush());
    output.code
}

fn fail(error: Error, json: bool) -> i32 {
    if json {
        println!(
            "{}",
            json!({"ok":false,"error":{"code":error.kind.code(),"message":error.message}})
        );
    } else {
        eprintln!("thencee: {}", error.message);
    }
    error.kind.exit_code()
}
