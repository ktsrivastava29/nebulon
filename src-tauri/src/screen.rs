//! Instant status from what Claude Code prints, alongside its hooks.
//! Hooks miss some changes (pressing Esc fires no `Stop` hook, so a session
//! looked "working" forever) and arrive with a delay (each runs a process).
//! The terminal output has them immediately:
//! - Claude sets the terminal title with a spinner (◐ ◑ …) while it works and
//!   ✳ when it waits for you;
//! - a permission box ("Do you want to proceed?" with "1. Yes") means it's
//!   blocked on your approval;
//! - "Interrupted · What should Claude do instead?" after Esc or "No".

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Working,
    Ready,
    Approval,
    Interrupted,
}

const SPINNERS: &[char] = &['◐', '◓', '◑', '◒', '⠂', '⠐', '⠄', '⠠', '⠈', '⠁', '⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

fn find_all(hay: &[u8], needle: &[u8]) -> Vec<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return vec![];
    }
    (0..=hay.len() - needle.len()).filter(|&i| &hay[i..i + needle.len()] == needle).collect()
}

/// The visible text of terminal output: cursor-forward moves (which Claude's
/// renderer uses for spaces) become spaces, other escape sequences go.
pub fn plain(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if data[i] != 0x1b {
            out.push(data[i]);
            i += 1;
            continue;
        }
        match data.get(i + 1) {
            Some(b'[') => {
                let mut j = i + 2;
                while j < data.len() && !(0x40..=0x7e).contains(&data[j]) {
                    j += 1;
                }
                if j < data.len() && data[j] == b'C' {
                    let n = std::str::from_utf8(&data[i + 2..j]).ok().and_then(|n| n.parse::<usize>().ok()).unwrap_or(1).min(200);
                    out.resize(out.len() + n.max(1), b' ');
                }
                i = j + 1;
            }
            Some(b']') => {
                let mut j = i + 2;
                while j < data.len() && data[j] != 0x07 && !(data[j] == 0x1b && data.get(j + 1) == Some(&b'\\')) {
                    j += 1;
                }
                i = if j < data.len() && data[j] == 0x1b { j + 2 } else { j + 1 };
            }
            _ => i += 2,
        }
    }
    out
}

/// Signals in `data`, in the order they appear. Callers pass the end of the
/// previous chunk in front of the new one so sequences split across reads
/// are seen; `from` is where the new bytes start: signals that ended before
/// it were already reported with the previous chunk.
pub fn scan(data: &[u8], from: usize) -> Vec<Signal> {
    let mut found: Vec<(usize, Signal)> = vec![];
    for start in find_all(data, b"\x1b]0;").into_iter().chain(find_all(data, b"\x1b]2;")) {
        let rest = &data[start + 4..];
        let end = rest.iter().position(|&b| b == 0x07 || b == 0x1b).unwrap_or(rest.len().min(8));
        let first = std::str::from_utf8(&rest[..end.min(rest.len())]).ok().and_then(|t| t.chars().next());
        let sig = match first {
            Some('✳') => Some(Signal::Ready),
            Some(c) if SPINNERS.contains(&c) => Some(Signal::Working),
            _ => None,
        };
        let complete = end < rest.len();
        if let (Some(s), true) = (sig, complete) {
            found.push((start + 4 + end + 1, s));
        }
    }
    found.retain(|(i, _)| *i > from);
    // Text is matched on the visible text; positions there are compared with
    // where the new bytes start in the visible text.
    let text = plain(data);
    let text_from = plain(&data[..from]).len();
    let mut texts: Vec<(usize, Signal)> = vec![];
    for i in find_all(&text, "What should Claude do instead".as_bytes()) {
        texts.push((i + "What should Claude do instead".len(), Signal::Interrupted));
    }
    // The permission box: its question and its numbered "Yes" option.
    let yes = find_all(&text, b"1. Yes");
    if !yes.is_empty() {
        for i in find_all(&text, b"Do you want to") {
            if let Some(&y) = yes.iter().find(|&&y| y > i && y - i < 4000) {
                texts.push((y + b"1. Yes".len(), Signal::Approval));
            }
        }
    }
    texts.retain(|(i, _)| *i > text_from);
    // Titles first, then text: when Claude stops for approval or after Esc the
    // ✳ title and the box/message arrive together, and the text is the more
    // specific of the two.
    found.sort_by_key(|(i, _)| *i);
    found.dedup_by_key(|(i, _)| *i);
    let titles: Vec<Signal> = found.into_iter().map(|(_, s)| s).collect();
    texts.sort_by_key(|(i, _)| *i);
    texts.dedup_by_key(|(i, _)| *i);
    let mut all = titles;
    all.extend(texts.into_iter().map(|(_, s)| s));
    all
}


#[cfg(test)]
mod tests {
    use super::*;
    use Signal::*;

    #[test]
    fn titles() {
        assert_eq!(scan("\x1b]0;◐ Fix tests\x07".as_bytes(), 0), [Working]);
        assert_eq!(scan("\x1b]0;✳ Fix tests\x07".as_bytes(), 0), [Ready]);
        assert_eq!(scan("\x1b]2;⠂ x\x1b\\".as_bytes(), 0), [Working]);
        assert_eq!(scan("\x1b]0;C:\\Windows\\cmd.exe\x07".as_bytes(), 0), []);
        assert_eq!(scan("\x1b]0;◑ a\x07 text \x1b]0;✳ a\x07".as_bytes(), 0), [Working, Ready]);
    }

    #[test]
    fn approval_needs_the_options() {
        let prompt = "Bash command\r\n Do you want to proceed?\r\n ❯ 1. Yes\r\n   2. No";
        assert_eq!(scan(prompt.as_bytes(), 0), [Approval]);
        // Prose that merely asks a question is not a permission box.
        assert_eq!(scan(b"Do you want to deploy it now?", 0), []);
    }

    #[test]
    fn escape_coded_text() {
        let raw = b"\x1b[33;4HDo\x1b[1Cyou\x1b[1Cwant\x1b[1Cto\x1b[1Cproceed?\x1b[34;4H\x1b[38;2;1;2;3m\xe2\x9d\xaf 1. \x1b[mYes\x1b[35;4H2. No";
        assert_eq!(scan(raw, 0), [Approval]);
        assert_eq!(plain(b"a\x1b[3Cb\x1b]0;t\x07c"), b"a   bc");
    }

    #[test]
    fn interrupt() {
        let s = "  \u{23bf}  Interrupted \u{b7} What should Claude do instead?";
        assert_eq!(scan(s.as_bytes(), 0), [Interrupted]);
    }

    #[test]
    fn carried_bytes_are_not_reported_twice() {
        let prev = "\x1b]0;◐ a\x07";
        let mut joined = prev.as_bytes().to_vec();
        let from = joined.len();
        joined.extend_from_slice("\x1b]0;✳ a\x07".as_bytes());
        assert_eq!(scan(&joined, from), [Ready]);
        // A title split across two reads is still found.
        let whole = "\x1b]0;✳ title\x07".as_bytes();
        let (a, b) = whole.split_at(3);
        let mut j = a.to_vec();
        let from = j.len();
        j.extend_from_slice(b);
        assert_eq!(scan(&j, from), [Ready]);
    }
}
