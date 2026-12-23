//! The project's feature inventory, read from the same file as the
//! documentation, so the app never claims more or less than the plan does.

const CSV: &str = include_str!("../../docs/inventory.csv");

/// How far a feature has come, from least to most.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Stage {
    /// PLANNED or OPTIONAL: not built.
    Planned,
    Simulated,
    Implemented,
    Validated,
}

/// Fields of one CSV line; quotes may surround a field and double inside it.
fn fields(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                out.last_mut().expect("one field").push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(String::new()),
            c => out.last_mut().expect("one field").push(c),
        }
    }
    out
}

/// The file, split once: a page asks for stages in every frame.
fn rows() -> &'static [Vec<String>] {
    static ROWS: std::sync::OnceLock<Vec<Vec<String>>> = std::sync::OnceLock::new();
    ROWS.get_or_init(|| CSV.lines().skip(1).map(fields).collect())
}

/// The stage of one feature, or `None` if the inventory has no such id.
pub fn stage(id: &str) -> Option<Stage> {
    let row = rows().iter().find(|f| f[0] == id)?;
    Some(match row.get(3)?.as_str() {
        "HARDWARE VALIDATED" => Stage::Validated,
        "IMPLEMENTED" => Stage::Implemented,
        "SIMULATED" => Stage::Simulated,
        _ => Stage::Planned,
    })
}

/// The least advanced of several features.
pub fn least(ids: &[&str]) -> Stage {
    ids.iter()
        .map(|id| stage(id).unwrap_or(Stage::Planned))
        .min()
        .unwrap_or(Stage::Planned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_fields_keep_their_commas() {
        assert_eq!(fields("a,\"b, \"\"c\"\"\",,d"), ["a", "b, \"c\"", "", "d"]);
    }

    #[test]
    fn stages_come_from_the_project_file() {
        assert!(CSV.starts_with("id,area,feature,status,"));
        assert!(CSV.lines().skip(1).all(|l| fields(l).len() == 9));
        assert_eq!(stage("no such feature"), None);
        assert!(stage("SW-REPLAY") >= Some(Stage::Implemented));
        assert_eq!(least(&["SW-REPLAY", "no such feature"]), Stage::Planned);
    }
}
