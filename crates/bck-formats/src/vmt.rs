//! Source Engine `.vmt` (Valve Material Type) parser for VTMB.

/// Parsed `.vmt` material metadata.
#[derive(Debug, Clone, Default)]
pub struct VmtMaterial {
    pub shader: String,
    pub include: Option<String>,
    pub base_texture: Option<String>,
    pub bump_map: Option<String>,
    pub translucent: bool,
    pub alpha_test: bool,
    pub decal: bool,
    pub decal_scale: Option<f32>,
    /// Adds its color to what is behind it (glows, light beams).
    pub additive: bool,
    /// Not affected by light.
    pub self_lit: bool,
    pub properties: Vec<(String, String)>,
}

impl VmtMaterial {
    /// Parses a VTMB `.vmt` text file and extracts shader name, `$basetexture`, `$bumpmap`, etc.
    pub fn parse(text: &str) -> Self {
        let mut mat = Self::default();
        let mut in_block = false;

        for raw_line in text.lines() {
            // Strip `//` line comments
            let line = match raw_line.find("//") {
                Some(idx) => &raw_line[..idx],
                None => raw_line,
            }
            .trim();
            if line.is_empty() {
                continue;
            }
            if line == "{" {
                in_block = true;
                continue;
            }
            if line == "}" {
                in_block = false;
                continue;
            }

            let tokens = tokenize_kv(line);
            if !in_block {
                if mat.shader.is_empty()
                    && let Some(first) = tokens.first()
                {
                    mat.shader = first.clone();
                }
                continue;
            }

            if tokens.len() >= 2 {
                let key = tokens[0].to_ascii_lowercase();
                let val = tokens[1].clone();
                match key.as_str() {
                    "include" => {
                        mat.include = Some(val.replace('\\', "/").trim_start_matches('/').to_owned());
                    }
                    "$basetexture" => {
                        mat.base_texture = Some(val.replace('\\', "/").trim_start_matches('/').to_owned());
                    }
                    "$bumpmap" => {
                        mat.bump_map = Some(val.replace('\\', "/").trim_start_matches('/').to_owned());
                    }
                    "$translucent" | "$vertexalpha" => mat.translucent |= is_on(&val),
                    "$alphatest" => mat.alpha_test = is_on(&val),
                    "$additive" => mat.additive = is_on(&val),
                    "$selfillum" => mat.self_lit = is_on(&val),
                    "$decal" => mat.decal = is_on(&val),
                    "$decalscale" => {
                        if let Ok(scale) = val.parse::<f32>() {
                            mat.decal_scale = Some(scale);
                        }
                    }
                    _ => {}
                }
                mat.properties.push((key, val));
            }
        }
        mat.self_lit |= ["unlitgeneric", "sprite"].contains(&mat.shader.to_ascii_lowercase().as_str());
        mat
    }

    /// Returns the VFS path to the `.tth` header for `$basetexture` (e.g. `materials/foo/bar.tth`).
    pub fn base_texture_tth_path(&self) -> Option<String> {
        let tex = self.base_texture.as_deref()?;
        let stripped = tex.strip_suffix(".vtf").or_else(|| tex.strip_suffix(".tth")).unwrap_or(tex);
        Some(format!("materials/{stripped}.tth"))
    }
}

/// The value of a material's own line, not of the blocks inside it. The last one counts.
pub fn value(text: &str, key: &str) -> Option<String> {
    let mut found = None;
    each_line(text, |line, depth, tokens| {
        if depth == 1 && tokens.len() > 1 && tokens[0].eq_ignore_ascii_case(key) {
            found = Some(tokens[1].clone());
        }
        Some(line.to_owned())
    });
    found
}

/// The text of a material with another value for one of its own lines, or without it. All else stays
/// as it is written.
pub fn with_value(text: &str, key: &str, value: Option<&str>) -> String {
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let new = value.map(|v| format!("\t\"{key}\" \"{v}\""));
    let mut there = false;
    let out = each_line(text, |line, depth, tokens| {
        if depth != 1 || !tokens.first().is_some_and(|t| t.eq_ignore_ascii_case(key)) {
            return Some(line.to_owned());
        }
        let first = !std::mem::replace(&mut there, true);
        new.clone().filter(|_| first)
    });
    match (new, out.find('{')) {
        (Some(new), Some(open)) if !there => format!("{}{end}{new}{}", &out[..=open], &out[open + 1..]),
        _ => out,
    }
}

/// Goes through the lines: `each` gets a line, how many blocks it is in, and its words.
fn each_line(text: &str, mut each: impl FnMut(&str, i32, &[String]) -> Option<String>) -> String {
    let mut depth = 0;
    let mut out = String::with_capacity(text.len());
    for whole in text.split_inclusive('\n') {
        let line = whole.trim_end_matches(['\r', '\n']);
        let tokens = tokenize_kv(line.split("//").next().unwrap_or(line));
        if let Some(new) = each(line, depth, &tokens) {
            out.push_str(&new);
            out.push_str(&whole[line.len()..]);
        }
        depth += tokens.iter().map(|t| i32::from(t == "{") - i32::from(t == "}")).sum::<i32>();
    }
    out
}

fn is_on(value: &str) -> bool {
    value.trim().parse::<f32>().is_ok_and(|v| v != 0.0)
}

fn tokenize_kv(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'"' {
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            out.push(line[start..i].to_owned());
            if i < bytes.len() {
                i += 1;
            }
        } else {
            let start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            out.push(line[start..i].to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_changes_and_the_rest_stays() {
        let text = "\"LightmappedGeneric\"\t// a wall\r\n{\r\n\t\"$basetexture\" \"a/b\"\r\n\t$Scale 2 // two\r\n\tProxies\r\n\t{\r\n\t\t\"$scale\" 5\r\n\t}\r\n}\r\n";
        assert_eq!(value(text, "$scale").as_deref(), Some("2"));
        assert_eq!(value(text, "$none"), None);
        let other = with_value(text, "$scale", Some("3"));
        assert_eq!(other, text.replace("\t$Scale 2 // two", "\t\"$scale\" \"3\""));
        assert_eq!(with_value(&other, "$scale", None), text.replace("\t$Scale 2 // two\r\n", ""));
        let more = with_value(text, "$new", Some("1 1"));
        assert_eq!(value(&more, "$new").as_deref(), Some("1 1"));
        assert_eq!(with_value(&more, "$new", None), text);
    }

    #[test]
    fn parses_vtmb_vmt_material() {
        let src = r#"
        "LightmappedGeneric"
        {
            "$basetexture" "concrete\sm_sidewalk01"
            "$bumpmap" "concrete/sm_sidewalk01_normal"
            "$alphatest" 1 // cutout
        }
        "#;
        let mat = VmtMaterial::parse(src);
        assert_eq!(mat.shader, "LightmappedGeneric");
        assert_eq!(mat.base_texture.as_deref(), Some("concrete/sm_sidewalk01"));
        assert_eq!(
            mat.base_texture_tth_path().as_deref(),
            Some("materials/concrete/sm_sidewalk01.tth")
        );
        assert!(mat.alpha_test);
    }
}
