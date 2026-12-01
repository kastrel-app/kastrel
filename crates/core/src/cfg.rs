//! BepInEx-style `.cfg` parser/saver (same normalisation as r2modman's structured editor).

#[derive(Debug, Clone, PartialEq)]
pub struct Comment {
    pub is_description: bool,
    pub display: String,
    pub raw: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayType {
    Boolean,
    MultiSelect,
    SingleSelect,
    Input,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub value: String,
    pub original: String,
    pub comments: Vec<Comment>,
    pub display: DisplayType,
}

impl Entry {
    pub fn options(&self) -> Vec<String> {
        let mut v: Vec<String> = match self.display {
            DisplayType::Boolean => vec!["true".into(), "false".into()],
            DisplayType::SingleSelect | DisplayType::MultiSelect => {
                let mut o: Vec<String> = self
                    .comments
                    .iter()
                    .find(|c| c.raw.contains("# Acceptable values:"))
                    .map(|c| {
                        let idx = c.raw.find("# Acceptable values:").unwrap() + "# Acceptable values:".len();
                        c.raw[idx..].split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
                    })
                    .unwrap_or_default();
                o.sort();
                o
            }
            DisplayType::Input => vec![],
        };
        if self.display != DisplayType::MultiSelect && self.display != DisplayType::Input && !v.contains(&self.value) {
            v.push(self.value.clone());
        }
        v
    }
    pub fn multi_values(&self) -> Vec<String> {
        self.value.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
    }
    pub fn default_value(&self) -> Option<String> {
        self.comments.iter().find_map(|c| c.raw.trim().strip_prefix("# Default value:").map(|s| s.trim().to_string()))
    }
    pub fn is_dirty(&self) -> bool {
        self.value != self.original
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub name: String,
    pub entries: Vec<Entry>,
}

pub fn parse(text: &str) -> Vec<Section> {
    let mut sections: Vec<Section> = vec![Section { name: String::new(), entries: vec![] }];
    let mut lines: Vec<String> = vec![];
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        let t = line.trim();
        if t.starts_with('[') {
            let last = sections.last_mut().unwrap();
            last.entries = build_entries(&lines);
            let name = if t.len() >= 2 { t[1..t.len() - 1].to_string() } else { String::new() };
            sections.push(Section { name, entries: vec![] });
            lines.clear();
        } else if !t.is_empty() {
            lines.push(t.to_string());
        }
    }
    sections.last_mut().unwrap().entries = build_entries(&lines);
    sections.into_iter().filter(|s| !s.name.is_empty()).collect()
}

fn build_entries(lines: &[String]) -> Vec<Entry> {
    let mut out = vec![];
    let mut comments: Vec<String> = vec![];
    for l in lines {
        if l.starts_with('#') {
            comments.push(l.clone());
        } else if l.find('=').map(|i| i > 0).unwrap_or(false) {
            let i = l.find('=').unwrap();
            let name = l[..i].trim().to_string();
            let value = l[i + 1..].trim().to_string();
            let display = if comments.iter().any(|c| c.contains("# Setting type: Boolean")) {
                DisplayType::Boolean
            } else if comments.iter().any(|c| c.contains("# Multiple values can be set at the same time by separating them with")) {
                DisplayType::MultiSelect
            } else if comments.iter().any(|c| c.contains("# Acceptable values:")) {
                DisplayType::SingleSelect
            } else {
                DisplayType::Input
            };
            let cs = comments
                .iter()
                .filter(|c| !c.trim()[1..].is_empty())
                .map(|c| {
                    if let Some(rest) = c.strip_prefix("##") {
                        Comment { is_description: true, display: rest.trim().to_string(), raw: c.clone() }
                    } else {
                        Comment { is_description: false, display: c[1..].trim().to_string(), raw: c.clone() }
                    }
                })
                .collect();
            out.push(Entry { name, original: value.clone(), value, comments: cs, display });
            comments.clear();
        }
    }
    out
}

pub fn serialize(sections: &[Section]) -> String {
    let mut s = String::new();
    for sec in sections {
        if !sec.name.trim().is_empty() {
            s.push_str(&format!("[{}]\n\n", sec.name));
        }
        for e in &sec.entries {
            let c: Vec<&str> = e.comments.iter().map(|c| c.raw.as_str()).collect();
            if !c.is_empty() {
                s.push_str(&c.join("\n"));
                s.push('\n');
            }
            s.push_str(&format!("{} = {}\n\n", e.name, e.value));
        }
    }
    s
}

/// Rewrite only the changed `key = value` lines, keeping everything else (Kastrel's
/// non-destructive save; the r2modman-normalised `serialize` is also available).
pub fn patch_text(original: &str, sections: &[Section]) -> String {
    let mut cur = String::new();
    let mut out = String::with_capacity(original.len());
    let ends_nl = original.ends_with('\n');
    let lines: Vec<&str> = original.split('\n').collect();
    for (i, raw) in lines.iter().enumerate() {
        let line = raw.trim_end_matches('\r');
        let cr = raw.ends_with('\r');
        let t = line.trim();
        let mut written = false;
        if t.starts_with('[') && t.len() >= 2 {
            cur = t[1..t.len() - 1].to_string();
        } else if !t.starts_with('#') && t.find('=').map(|i| i > 0).unwrap_or(false) {
            let k = t[..t.find('=').unwrap()].trim();
            if let Some(e) = sections.iter().find(|s| s.name == cur).and_then(|s| s.entries.iter().find(|e| e.name == k)) {
                if e.is_dirty() {
                    let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
                    out.push_str(&format!("{indent}{} = {}", e.name, e.value));
                    written = true;
                }
            }
        }
        if !written {
            out.push_str(line);
        }
        if cr {
            out.push('\r');
        }
        if i + 1 < lines.len() {
            out.push('\n');
        }
    }
    if ends_nl && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Set `key` in `section` (used for doorstop_config.ini). Creates the key if missing.
pub fn set_value(text: &str, section: &str, key: &str, value: &str) -> String {
    let mut secs = parse(text);
    let mut found = false;
    for s in &mut secs {
        if s.name == section {
            for e in &mut s.entries {
                if e.name == key {
                    e.value = value.to_string();
                    found = true;
                }
            }
            if !found {
                s.entries.push(Entry {
                    name: key.into(),
                    value: value.into(),
                    original: String::new(),
                    comments: vec![],
                    display: DisplayType::Input,
                });
                found = true;
            }
        }
    }
    if !found {
        return format!("{text}\n[{section}]\n{key} = {value}\n");
    }
    patch_text_or_append(text, &secs)
}

fn patch_text_or_append(text: &str, secs: &[Section]) -> String {
    let patched = patch_text(text, secs);
    // keys that did not exist are appended by serialize fallback
    let reparsed = parse(&patched);
    let missing = secs.iter().any(|s| {
        s.entries.iter().any(|e| !reparsed.iter().any(|r| r.name == s.name && r.entries.iter().any(|x| x.name == e.name)))
    });
    if missing { serialize(secs) } else { patched }
}

#[cfg(test)]
#[path = "tests/cfg.rs"]
mod tests;
