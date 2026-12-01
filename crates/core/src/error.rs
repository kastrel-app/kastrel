use std::fmt;

/// User-facing error: a short title, a message and an optional suggestion
/// (mirrors r2modman's `R2Error(name, message, solution)`).
#[derive(Debug, Clone, PartialEq)]
pub struct Error {
    pub title: String,
    pub message: String,
    pub solution: Option<String>,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self { title: title.into(), message: message.into(), solution: None }
    }
    pub fn with_solution(mut self, s: impl Into<String>) -> Self {
        self.solution = Some(s.into());
        self
    }
    pub fn msg(message: impl Into<String>) -> Self {
        Self::new("Error", message)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.title, self.message)?;
        if let Some(s) = &self.solution {
            write!(f, " ({s})")?;
        }
        Ok(())
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        let hint = match e.kind() {
            std::io::ErrorKind::PermissionDenied => {
                Some("Is the game still running? If so, close it and try again.")
            }
            _ => None,
        };
        let mut err = Error::new("File system error", e.to_string());
        if let Some(h) = hint {
            err = err.with_solution(h);
        }
        err
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::new("Invalid JSON", e.to_string())
    }
}

impl From<serde_yaml_ng::Error> for Error {
    fn from(e: serde_yaml_ng::Error) -> Self {
        Error::new("Invalid YAML", e.to_string())
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        Error::new("Zip error", e.to_string())
    }
}

impl From<walkdir::Error> for Error {
    fn from(e: walkdir::Error) -> Self {
        Error::new("File system error", e.to_string())
    }
}

impl From<ureq::Error> for Error {
    fn from(e: ureq::Error) -> Self {
        match e {
            ureq::Error::Status(code, resp) => {
                let body = resp.into_string().unwrap_or_default();
                let detail = serde_json::from_str::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|v| v.get("detail").and_then(|d| d.as_str()).map(String::from));
                match code {
                    429 => Error::new(
                        "Too many attempts in a short period of time",
                        detail.unwrap_or_else(|| "Please wait a moment and try again.".into()),
                    ),
                    404 => Error::new("Not found", "404: Server responded with \"404: Not Found\"."),
                    _ => Error::new("Request failed", format!("Failed with code: {code}.\n{}", detail.unwrap_or(body))),
                }
            }
            ureq::Error::Transport(t) => Error::new("Network error", t.to_string()).with_solution(
                "Check your internet connection, or try switching the CDN in the settings.",
            ),
        }
    }
}

/// Convenience: attach a title to any error.
pub trait Context<T> {
    fn ctx(self, title: &str) -> Result<T>;
}

impl<T, E: Into<Error>> Context<T> for std::result::Result<T, E> {
    fn ctx(self, title: &str) -> Result<T> {
        self.map_err(|e| {
            let mut e: Error = e.into();
            e.message = format!("{}: {}", e.title, e.message);
            e.title = title.to_string();
            e
        })
    }
}

#[cfg(test)]
#[path = "tests/error.rs"]
mod tests;
