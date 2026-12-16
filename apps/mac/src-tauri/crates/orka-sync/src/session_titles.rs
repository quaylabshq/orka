//! Display and redaction rules for native titles and prompt summaries.
use std::sync::LazyLock;

static CONTEXT_BLOCKS: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?s)<(?:environment_context|INSTRUCTIONS|user_instructions|system-reminder|local-command-caveat|command-name|command-message|command-args|local-command-stdout|local-command-stderr|in-app-browser-context|external_codex_apps_open_page)(?:\s[^>]*)?>.*?</(?:environment_context|INSTRUCTIONS|user_instructions|system-reminder|local-command-caveat|command-name|command-message|command-args|local-command-stdout|local-command-stderr|in-app-browser-context|external_codex_apps_open_page)>").unwrap()
});

/// Parse escapes, visible link text and character references left to right.
/// Skill mentions should keep the label without consuming the title with a path.
static INLINE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(concat!(
        r"\\([!-/:-@\[-`{-~])",
        r"|!?\[((?:\\.|[^\]\\\n])*)\]\((?:[^()\n]|\([^()\n]*\))*\)",
        r"|&(?:#[xX]([0-9a-fA-F]{1,6})|#([0-9]{1,7})|(amp|lt|gt|quot|apos|nbsp));",
    ))
    .unwrap()
});

pub(crate) fn clean_request(text: &str) -> Option<String> {
    let text = text
        .split_once("## My request:")
        .map_or(text, |(_, request)| request);
    let clean = CONTEXT_BLOCKS.replace_all(text, "");
    let clean = clean.trim();
    if clean.is_empty()
        || clean.starts_with("# AGENTS.md instructions")
        || clean.starts_with("<environment_context")
        || clean.starts_with("<local-command")
        || clean.starts_with("<command-")
        || clean.starts_with("<INSTRUCTIONS")
        || clean.starts_with("<user_instructions")
        || clean.starts_with("<turn_aborted")
        || clean.starts_with("<task-notification")
        || clean.starts_with("<external_codex_apps")
        || clean.starts_with("This session is being continued from a previous conversation")
        || clean.starts_with("You are continuing a task from a previous context window")
        // A side conversation can start with a notice before the first request.
        || clean.starts_with("Side conversation boundary.")
    {
        return None;
    }
    Some(clean.to_owned())
}

fn inline_text(text: &str) -> String {
    INLINE
        .replace_all(text, |inline: &regex::Captures| {
            if let Some(escaped) = inline.get(1) {
                return escaped.as_str().to_owned();
            }
            if let Some(link) = inline.get(2) {
                return inline_text(link.as_str());
            }
            let decoded = if let Some(hex) = inline.get(3) {
                u32::from_str_radix(hex.as_str(), 16)
                    .ok()
                    .and_then(char::from_u32)
            } else if let Some(decimal) = inline.get(4) {
                decimal.as_str().parse().ok().and_then(char::from_u32)
            } else {
                Some(match &inline[5] {
                    "amp" => '&',
                    "lt" => '<',
                    "gt" => '>',
                    "quot" => '"',
                    "apos" => '\'',
                    _ => ' ',
                })
            };
            match decoded {
                Some(character) if character.is_control() => " ".to_owned(),
                Some(character) => character.to_string(),
                None => inline[0].to_owned(),
            }
        })
        .into_owned()
}

/// One Markdown source line as the plain text a reader sees.
fn plain_line(line: &str) -> String {
    let line = line.trim().trim_start_matches('#').trim_start();
    let line = ["- ", "* ", "+ "]
        .iter()
        .find_map(|bullet| line.strip_prefix(bullet))
        .unwrap_or(line);
    inline_text(&line.replace("**", ""))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A single display line, clipped at a word boundary.
pub fn title_line(text: &str) -> Option<String> {
    let title = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return None;
    }
    if title.chars().count() <= 120 {
        return Some(title);
    }
    let clipped: String = title.chars().take(120).collect();
    Some(format!(
        "{}…",
        clipped
            .rsplit_once(' ')
            .map_or(clipped.as_str(), |(words, _)| words)
    ))
}

pub fn request_text(text: &str) -> Option<String> {
    title_line(&request_line(text)?)
}

/// The first request as plain text, before clipping. A skill mention keeps the
/// request after it on its own line, so line-based redaction still applies.
pub fn request_line(text: &str) -> Option<String> {
    let clean = clean_request(text)?;
    let mut lines = clean
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take_while(|line| {
            !line.trim_start_matches('#').trim_start().starts_with('<') && !line.starts_with("```")
        })
        .map(plain_line);
    let mut title = lines.next()?;
    // A leading skill mention names the workflow; the request follows it.
    while title.split_whitespace().all(|word| word.starts_with('$')) {
        let Some(next) = lines.next() else { break };
        title = format!("{title}\n{next}");
    }
    Some(title)
}

/// Orka's title for a session without a readable request.
pub const UNTITLED: &str = "Imported session";

pub fn name_title(name: &str) -> Option<String> {
    title_line(&name_line(name)?)
}

/// Native names are plain text, but an imported thread carries the title Orka
/// wrote when importing it, which can predate this cleanup: setup text, escaped
/// Markdown, a lone skill mention or the untitled placeholder, with " (copy)" on a
/// forked import. Returns the name as one line, before clipping.
pub fn name_line(name: &str) -> Option<String> {
    let name = clean_request(name)?;
    let line = name.lines().map(str::trim).find(|line| !line.is_empty())?;
    if line.starts_with('<') {
        return None;
    }
    let line = inline_text(line)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let named = line.trim_end_matches(" (copy)") != UNTITLED
        && !line.split_whitespace().all(|word| word.starts_with('$'));
    named.then_some(line)
}

/// Redacted once the line is plain text, since escaped Markdown can hide a secret
/// from recognition, and before clipping, which can cut one short of it.
pub fn redacted_title(text: &str, line: fn(&str) -> Option<String>) -> Option<String> {
    let line = crate::session_redaction::SessionRedactor::text(&line(text)?);
    title_line(&line)
}
