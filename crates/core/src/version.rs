use serde::{Deserialize, Serialize};
use std::fmt;

/// `major.minor.patch`, compared numerically. Invalid strings parse to 0.0.0 (as r2modman does).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    pub const fn new(major: u64, minor: u64, patch: u64) -> Self {
        Self { major, minor, patch }
    }

    pub fn parse(s: &str) -> Self {
        let parts: Vec<&str> = s.trim().split('.').collect();
        if parts.len() != 3 {
            return Self::default();
        }
        let mut out = [0u64; 3];
        for (i, p) in parts.iter().enumerate() {
            let p = p.trim();
            if p.is_empty() {
                out[i] = 0;
                continue;
            }
            match p.parse::<u64>() {
                Ok(v) => out[i] = v,
                Err(_) => match p.parse::<f64>() {
                    Ok(f) if f.fract() == 0.0 && f >= 0.0 => out[i] = f as u64,
                    _ => return Self::default(),
                },
            }
        }
        Self::new(out[0], out[1], out[2])
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Split `Owner-Name-1.2.3` into (`Owner-Name`, `1.2.3`). Requires at least 3 hyphen parts.
pub fn split_dependency(dep: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = dep.split('-').collect();
    if parts.len() < 3 {
        return None;
    }
    let version = parts[parts.len() - 1].to_string();
    Some((parts[..parts.len() - 1].join("-"), version))
}

/// Name part of a dependency string (`substring(0, lastIndexOf('-'))`).
pub fn dependency_name(dep: &str) -> &str {
    match dep.rfind('-') {
        Some(i) => &dep[..i],
        None => dep,
    }
}

#[cfg(test)]
#[path = "tests/version.rs"]
mod tests;
