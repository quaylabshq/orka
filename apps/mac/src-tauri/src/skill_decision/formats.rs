//! Merge short file conversion specifications whose entire contents describe
//! independent input, output and display-name fields. Every supported field
//! stands on its own: references to other fields and arbitrary prose are opaque.
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Field {
    Input,
    Output,
    Title,
    InputEncoding,
    OutputEncoding,
    Validation,
}

const FORMATS: &[&str] = &[
    "CSV", "TSV", "JSON", "JSONL", "YAML", "TOML", "XML", "HTML", "Markdown", "PDF", "PNG", "JPEG",
    "SVG", "Parquet",
];
const ENCODINGS: &[&str] = &["UTF-8", "UTF-16", "ASCII"];

/// A quoted single display word can be renamed independently of the I/O
/// settings. Keep names that can describe a format, such as "Jsonify", in
/// review alongside acronyms and titles that contain instructions.
fn display_name(value: &str) -> bool {
    if value.is_empty()
        || value.len() > 64
        || !value.chars().all(char::is_alphabetic)
        || value.chars().all(char::is_uppercase)
    {
        return false;
    }
    let upper = value.to_ascii_uppercase();
    !FORMATS.iter().chain(ENCODINGS).any(|term| {
        let stem = term.split('-').next().unwrap_or(term);
        upper.contains(&stem.to_ascii_uppercase())
    })
}

// A MIME type denotes a literal format. Wildcards, parameters and free-text
// instructions are outside this grammar.
fn format(value: &str) -> bool {
    FORMATS.contains(&value)
        || value.split_once('/').is_some_and(|(kind, subtype)| {
            matches!(kind, "application" | "audio" | "image" | "text" | "video")
                && !subtype.is_empty()
                && subtype.len() <= 127
                && subtype.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
                && subtype
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b".+-".contains(&c))
        })
}

fn field(line: &str) -> Option<Field> {
    for (label, slot) in [
        ("Input format: ", Field::Input),
        ("Output format: ", Field::Output),
        ("Validation format: ", Field::Validation),
    ] {
        if let Some(value) = line.strip_prefix(label) {
            return format(value).then_some(slot);
        }
    }
    for (label, slot) in [
        ("Input encoding: ", Field::InputEncoding),
        ("Output encoding: ", Field::OutputEncoding),
    ] {
        if let Some(value) = line.strip_prefix(label) {
            return ENCODINGS.contains(&value).then_some(slot);
        }
    }
    let title = line.strip_prefix("title = \"")?.strip_suffix('"')?;
    display_name(title).then_some(Field::Title)
}

fn instruction(line: &str) -> Option<Field> {
    let words: Vec<_> = line.strip_suffix('.')?.split(' ').collect();
    match words.as_slice() {
        ["Read", "a" | "one", "file"] => Some(Field::InputEncoding),
        ["Read", "a" | "an" | "one", encoding, "file"] if ENCODINGS.contains(encoding) => {
            Some(Field::InputEncoding)
        }
        ["Write", "a" | "the", "report"] => Some(Field::Output),
        ["Write", "a" | "the", value, "report"] | ["Return" | "Write", value]
            if FORMATS.contains(value) =>
        {
            Some(Field::Output)
        }
        _ => None,
    }
}

fn split_line(line: &str) -> (&str, &str) {
    if let Some(body) = line.strip_suffix("\r\n") {
        (body, "\r\n")
    } else if let Some(body) = line.strip_suffix('\n') {
        (body, "\n")
    } else {
        (line, "")
    }
}

struct Line<'a> {
    field: Option<Field>,
    bytes: &'a str,
    ending: &'a str,
}

fn parse(text: &str) -> Option<Vec<Line<'_>>> {
    if text.len() > 4096 {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut scope = None;
    let mut lines = Vec::new();
    for raw in text.split_inclusive('\n') {
        let (body, ending) = split_line(raw);
        let slot = match body {
            "" => None,
            "# Parser" | "# Converter" | "# Formatter" if lines.is_empty() => None,
            "# Input" | "## Input" => {
                scope = Some(Field::Input);
                None
            }
            "# Output" | "## Output" => {
                scope = Some(Field::Output);
                None
            }
            "# Validate" | "## Validate" => {
                scope = Some(Field::Validation);
                None
            }
            _ => {
                let slot = field(body).or_else(|| instruction(body))?;
                let section = match slot {
                    Field::InputEncoding => Field::Input,
                    Field::OutputEncoding => Field::Output,
                    other => other,
                };
                if scope.is_some_and(|expected| expected != section) || !seen.insert(slot) {
                    return None;
                }
                Some(slot)
            }
        };
        lines.push(Line {
            field: slot,
            bytes: raw,
            ending,
        });
    }
    // Format and encoding on the same stream can constrain each other (a
    // binary PDF, for example). Leave such combinations outside this rule.
    if (seen.contains(&Field::Input) && seen.contains(&Field::InputEncoding))
        || (seen.contains(&Field::Output) && seen.contains(&Field::OutputEncoding))
    {
        return None;
    }
    // A validator consumes the output. Accept its contract only when the
    // complete document specifies exactly the same literal format.
    if seen.contains(&Field::Validation) {
        let named_format = |label: &str| text.lines().find_map(|line| line.strip_prefix(label));
        if named_format("Output format: ") != named_format("Validation format: ") {
            return None;
        }
    }
    (seen.len() >= 2).then_some(lines)
}

pub(super) fn merge(base: &str, versions: &[String]) -> Option<String> {
    let original = parse(base)?;
    let mut merged: Vec<_> = original.iter().map(|line| line.bytes).collect();
    for version in versions {
        let lines = parse(version)?;
        if lines.len() != original.len() {
            return None;
        }
        for ((old, new), result) in original.iter().zip(lines).zip(&mut merged) {
            if new.bytes == old.bytes {
                continue;
            }
            if old.field.is_none()
                || old.field != new.field
                || old.ending != new.ending
                || (*result != old.bytes && *result != new.bytes)
            {
                return None;
            }
            *result = new.bytes;
        }
    }
    let candidate = merged.concat();
    parse(&candidate)?;
    Some(candidate)
}

#[cfg(test)]
mod tests {
    use super::merge;

    fn reconcile(base: &str, shared: &str, local: &str) -> Option<String> {
        merge(base, &[shared.into(), base.into(), local.into()])
    }

    #[test]
    fn skill_decision_format_fields_preserve_bytes_and_editor_order() {
        for (base, a, b, expected) in [
            (
                "Output format: XML\r\nInput format: CSV\r\n",
                "Output format: XML\r\nInput format: TSV\r\n",
                "Output format: TOML\r\nInput format: CSV\r\n",
                "Output format: TOML\r\nInput format: TSV\r\n",
            ),
            (
                "# Converter\nRead one ASCII file.\n\n## Output\nWrite a YAML report.",
                "# Converter\nRead one UTF-16 file.\n\n## Output\nWrite a YAML report.",
                "# Converter\nRead one ASCII file.\n\n## Output\nWrite a TSV report.",
                "# Converter\nRead one UTF-16 file.\n\n## Output\nWrite a TSV report.",
            ),
            (
                "title = \"Export\"\n\n# Output\nReturn HTML.",
                "title = \"Résumé\"\n\n# Output\nReturn HTML.",
                "title = \"Export\"\n\n# Output\nReturn XML.",
                "title = \"Résumé\"\n\n# Output\nReturn XML.",
            ),
        ] {
            assert_eq!(reconcile(base, a, b).as_deref(), Some(expected));
            assert_eq!(reconcile(base, b, a).as_deref(), Some(expected));
        }
    }

    #[test]
    fn skill_decision_validates_the_complete_format_contract() {
        let base = "## Input\nInput format: text/csv\n## Output\nOutput format: PDF\n## Validate\nValidation format: PDF";
        let input = base.replace("text/csv", "text/tab-separated-values");
        let output = base.replace("PDF", "application/json");
        let both = input.replace("PDF", "application/json");
        assert_eq!(
            reconcile(base, &input, &output).as_deref(),
            Some(both.as_str())
        );
        assert!(reconcile(base, &input, &base.replacen("PDF", "application/json", 1)).is_none());
        assert!(reconcile(base, &input, &base.replace("PDF", "text/*")).is_none());
        assert!(reconcile(
            base,
            &input,
            &base.replace(
                "Input format: text/csv",
                "Input format: PDF\nInput encoding: UTF-8"
            )
        )
        .is_none());
    }

    #[test]
    fn skill_decision_format_fields_hold_unproved_and_contradictory_changes() {
        for (base, a, b) in [
            ("Input format: CSV\nOutput format: XML", "Input format: CSV\nOutput format: YAML", "Input format: CSV\nOutput format: TOML"),
            ("Read one file.\nReturn XML.", "Read one ASCII file.\nReturn XML.", "Read one file.\nReturn the input format."),
            ("Read one file.\nReturn XML.", "Read one ASCII file.\nReturn XML.", "Read one file.\nReturn XML.\nValidate JSON."),
            ("title = \"Export\"\nReturn XML.", "title = \"JSON only\"\nReturn XML.", "title = \"Export\"\nReturn CSV."),
            ("title = \"Export\"\nReturn XML.", "title = \"Jsonify\"\nReturn XML.", "title = \"Export\"\nReturn CSV."),
            ("title = \"Export\"\nReturn XML.", "title = \"PDF\"\nReturn XML.", "title = \"Export\"\nReturn CSV."),
            ("Read one file.\nReturn XML.", "Read one ASCII file.\r\nReturn XML.", "Read one file.\nReturn JSON."),
            ("# Output\nRead one file.\nReturn XML.", "# Output\nRead one ASCII file.\nReturn XML.", "# Output\nRead one file.\nReturn CSV."),
            ("Read one file.\nReturn XML.\nOutput format: XML", "Read one ASCII file.\nReturn XML.\nOutput format: XML", "Read one file.\nReturn YAML.\nOutput format: XML"),
            ("## Receive\nCollect input.\n## Archive\nRemove copies.", "## Receive\nReceive material that must never be stored.\n## Archive\nRemove copies.", "## Receive\nCollect input.\n## Archive\nKeep a permanent copy."),
            ("## Output\nProduce a report.\n## Check\nRead the results.", "## Output\nSerialize a YAML report.\n## Check\nRead the results.", "## Output\nProduce a report.\n## Check\nFail unless it parses as XML."),
            ("## Generate\nCreate a report.\n## Deliver\nSend the report.", "## Generate\nCreate new.txt.\n## Deliver\nSend the report.", "## Generate\nCreate a report.\n## Deliver\nSend old.txt exclusively."),
            ("Objet.\r\n\r\nArchive.\r\n", "Objet confidentiel.\r\n\r\nArchive.\r\n", "Objet.\r\n\r\nArchivage obligatoire.\r\n"),
            ("Entrada.\n\nSalida.", "Entrada privada.\n\nSalida.", "Entrada.\n\nPublicación obligatoria."),
        ] {
            assert!(reconcile(base, a, b).is_none(), "{a:?} and {b:?}");
        }
    }
}
