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
        write!(stdout, "{}", printable(&output.text))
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
        eprintln!("thencee: {}", printable(&error.message));
    }
    error.kind.exit_code()
}

/// Text without terminal control. Messages carry the service's words and
/// teammates' titles, so escape sequences and control characters other than
/// newlines and tabs are dropped: nothing can move the cursor, recolour the
/// terminal or rewrite what thencee printed. JSON output escapes them anyway.
fn printable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        // A control sequence: CSI up to its final byte, or a string such as
        // OSC up to BEL or ST. Any other escape takes one more character.
        let csi = match c {
            '\n' | '\t' => {
                out.push(c);
                continue;
            }
            '\u{1b}' => match chars.next() {
                Some('[') => true,
                Some(']' | 'P' | 'X' | '^' | '_') => false,
                Some('\n') => {
                    out.push('\n');
                    continue;
                }
                _ => continue,
            },
            '\u{9b}' => true,
            '\u{90}' | '\u{98}' | '\u{9d}' | '\u{9e}' | '\u{9f}' => false,
            c if c.is_control() => continue,
            c => {
                out.push(c);
                continue;
            }
        };
        // The sequence's body goes too. A line break always ends it.
        while let Some(c) = chars.next() {
            if c == '\n' {
                out.push(c);
                break;
            }
            if csi && ('\u{40}'..='\u{7e}').contains(&c) {
                break;
            }
            if !csi && matches!(c, '\u{7}' | '\u{9c}') {
                break;
            }
            if !csi && c == '\u{1b}' {
                chars.next_if_eq(&'\\');
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::printable;

    #[test]
    fn terminal_control_is_dropped() {
        assert_eq!(printable("plain\ttext\n"), "plain\ttext\n");
        assert_eq!(printable("\u{1b}[31mred\u{1b}[0m\r"), "red");
        assert_eq!(printable("\u{1b}[2J\u{1b}[1;1HDenied"), "Denied");
        // A hyperlink and a window title, ended by BEL and by ST.
        assert_eq!(
            printable("\u{1b}]8;;https://x.test\u{7}link\u{1b}]8;;\u{1b}\\ \u{1b}]0;title\u{7}"),
            "link "
        );
        assert_eq!(printable("\u{9b}2Jgone\u{0}\u{7f}"), "gone");
        // An unended string stops at the line's end.
        assert_eq!(printable("a\u{1b}]0;never ended\nnext"), "a\nnext");
        assert_eq!(printable("\u{1b}c\u{1b}"), "");
    }
}
