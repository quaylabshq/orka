//! Stream a fixed-size snapshot of a native transcript, retaining at most
//! one bounded record. Previews may show omissions. Exports must refuse them.
use std::io::BufRead;

pub const MAX_RECORD_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    Record,
    Oversized,
    Incomplete,
    End,
}

pub fn next_line(
    input: &mut impl BufRead,
    line: &mut Vec<u8>,
    offset: &mut u64,
    length: u64,
    check_cancelled: &impl Fn() -> Result<(), String>,
) -> Result<Line, String> {
    line.clear();
    let start = *offset;
    let mut omitted = false;
    while *offset < length {
        check_cancelled()?;
        let chunk = input.fill_buf().map_err(|error| error.to_string())?;
        let remaining = length - *offset;
        let chunk = &chunk[..(chunk.len() as u64).min(remaining) as usize];
        if chunk.is_empty() {
            return Err("transcript_snapshot_invalidated".into());
        }
        let newline = memchr::memchr(b'\n', chunk);
        let count = newline.map_or(chunk.len(), |index| index + 1);
        if !omitted && line.len() + count <= MAX_RECORD_BYTES {
            line.extend_from_slice(&chunk[..count]);
        } else {
            omitted = true;
            line.clear();
        }
        input.consume(count);
        *offset += count as u64;
        if newline.is_some() {
            return Ok(if omitted {
                Line::Oversized
            } else {
                Line::Record
            });
        }
    }
    Ok(if *offset == start {
        Line::End
    } else {
        Line::Incomplete
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_complete_lines_inside_the_snapshot() {
        let mut source = &b"{}\n{}\n"[..];
        let mut line = Vec::new();
        let mut offset = 0;
        assert_eq!(
            next_line(&mut source, &mut line, &mut offset, 4, &|| Ok(())).unwrap(),
            Line::Record
        );
        assert_eq!(line, b"{}\n");
        assert_eq!(
            next_line(&mut source, &mut line, &mut offset, 4, &|| Ok(())).unwrap(),
            Line::Incomplete
        );
        assert_eq!(source, b"}\n");
        assert_eq!(
            next_line(&mut source, &mut line, &mut offset, 4, &|| Ok(())).unwrap(),
            Line::End
        );
    }
}
