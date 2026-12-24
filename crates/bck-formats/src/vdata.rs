//! VTMB `vdata` & BLSE content safety validators (`stats.txt` fixed array counts, `blse/items.txt`).

/// Fixed stat array sizes enforced by VTMB's engine & BLSE (`vdata/system/stats.txt`).
pub const EXPECTED_ATTRIBUTES: usize = 35;
pub const EXPECTED_ABILITIES: usize = 13;
pub const EXPECTED_DISCIPLINES: usize = 17;
pub const EXPECTED_ACTIVE_DISCIPLINES: usize = 17;

/// Validates `vdata/system/stats.txt` block counts against VTMB's fixed internal arrays.
/// Returns a list of human-readable warnings/errors (empty means valid!).
pub fn validate_stats_txt(text: &str) -> Vec<String> {
    let mut warnings = Vec::new();
    let mut section: Option<&'static str> = None;
    let mut depth: i32 = 0;
    let mut counts = [0usize; 4]; // Attributes, Abilities, Disciplines, ActiveDisciplines

    for raw in text.lines() {
        let line = match raw.find("//") {
            Some(i) => &raw[..i],
            None => raw,
        }
        .trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        let word = lower
            .split(|c: char| c.is_ascii_whitespace() || c == '{' || c == '}')
            .next()
            .unwrap_or("")
            .trim_matches('"');
        if depth <= 1 {
            match word {
                "attributes" => section = Some("Attributes"),
                "abilities" => section = Some("Abilities"),
                "activedisciplines" => section = Some("ActiveDisciplines"),
                "disciplines" => section = Some("Disciplines"),
                _ => {}
            }
        }
        if let Some(sec) = section
            && word == "stat"
        {
            let idx = match sec {
                "Attributes" => 0,
                "Abilities" => 1,
                "Disciplines" => 2,
                _ => 3,
            };
            counts[idx] += 1;
        }
        depth += line.matches('{').count() as i32;
        depth -= line.matches('}').count() as i32;
        if depth <= 1 {
            section = None;
        }
    }

    let checks = [
        ("Attributes", counts[0], EXPECTED_ATTRIBUTES),
        ("Abilities", counts[1], EXPECTED_ABILITIES),
        ("Disciplines", counts[2], EXPECTED_DISCIPLINES),
        ("ActiveDisciplines", counts[3], EXPECTED_ACTIVE_DISCIPLINES),
    ];
    for (name, got, expected) in checks {
        if got > 0 && got != expected {
            warnings.push(format!(
                "{name} has {got} Stat entries, but VTMB/BLSE requires exactly {expected}"
            ));
        }
    }
    warnings
}

/// Validates a custom BLSE `blse/items.txt` class name (`item_<name>`, 6..=63 chars, `[a-z0-9_]`).
pub fn validate_blse_item_classname(name: &str) -> Result<(), String> {
    if !name.starts_with("item_") {
        return Err("Custom BLSE item classnames must start with `item_`.".into());
    }
    if name.len() < 6 || name.len() > 63 {
        return Err("Custom BLSE item classnames must be 6–63 characters long.".into());
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err("Use only lowercase ASCII letters, digits, and underscores (`a-z0-9_`).".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_blse_item_names_and_stats_counts() {
        assert!(validate_blse_item_classname("item_w_silver_katana").is_ok());
        assert!(validate_blse_item_classname("weapon_bad").is_err());
        assert!(validate_blse_item_classname("item_BadCase").is_err());

        let bad_stats = "Stats {\n  Disciplines {\n    Stat {}\n    Stat {}\n  }\n}\n";
        let warns = validate_stats_txt(bad_stats);
        assert_eq!(warns.len(), 1);
        assert!(warns[0].contains("Disciplines has 2"));
    }
}
