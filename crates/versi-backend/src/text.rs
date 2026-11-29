/// Strip ANSI CSI escape sequences and control characters, apply backspaces,
/// and trim the result.
#[must_use]
pub fn sanitize_terminal_text(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars();

    while let Some(ch) = chars.next() {
        match ch {
            '\u{1b}' => {
                if chars.as_str().starts_with('[') {
                    // Skip up to and including the final byte of the sequence.
                    chars.find(char::is_ascii_alphabetic);
                }
            }
            '\u{8}' => {
                output.pop();
            }
            '\n' | '\r' => output.push(ch),
            control if control.is_control() => {}
            _ => output.push(ch),
        }
    }

    output.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::sanitize_terminal_text;

    #[test]
    fn removes_ansi_escape_sequences() {
        let input = "\x1b[32m->     v20.11.0\x1b[0m\n  v18.19.1  ";
        assert_eq!(sanitize_terminal_text(input), "->     v20.11.0\n  v18.19.1");
    }

    #[test]
    fn handles_backspaces_and_control_chars() {
        let raw = "\u{1b}[2K^D\u{8}\u{8}00:00:00 █ 10.49 MiB/19.66 MiB (4.20 MiB/s, 2s)\r";
        assert_eq!(
            sanitize_terminal_text(raw),
            "00:00:00 █ 10.49 MiB/19.66 MiB (4.20 MiB/s, 2s)"
        );
    }
}
