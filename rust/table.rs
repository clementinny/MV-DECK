//! Text from outside in tables that people open with a spreadsheet.

/// A cell with any text. Quotes are doubled. A text that a spreadsheet would
/// take for a formula gets an apostrophe in front: what a stranger's tag or
/// radio packet says must not be carried out on somebody's computer.
pub fn cell(text: &str) -> String {
    let start = text.trim_start_matches(|c: char| c.is_whitespace() || c.is_control());
    let number = start.parse::<f64>().is_ok_and(f64::is_finite);
    let formula = start.starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠']) && !number;
    let mark = if formula { "'" } else { "" };
    format!("\"{mark}{}\"", text.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_become_text_and_numbers_stay() {
        for (text, want) in [
            ("hello", "\"hello\""),
            ("say \"hi\"", "\"say \"\"hi\"\"\""),
            ("=HYPERLINK(\"x\")", "\"'=HYPERLINK(\"\"x\"\")\""),
            ("@SUM(1)", "\"'@SUM(1)\""),
            ("\t=1+1", "\"'\t=1+1\""),
            ("-98", "\"-98\""),
            ("+3.5", "\"+3.5\""),
            ("-2+3", "\"'-2+3\""),
            ("", "\"\""),
        ] {
            assert_eq!(cell(text), want, "{text:?}");
        }
    }
}
