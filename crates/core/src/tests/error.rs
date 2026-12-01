use super::*;

#[test]
fn display_and_builders() {
    let e = Error::new("T", "m");
    assert_eq!(e.to_string(), "T: m");
    assert_eq!(e.clone().with_solution("s").to_string(), "T: m (s)");
    assert_eq!(Error::msg("x").title, "Error");
    let _: &dyn std::error::Error = &e;
}

#[test]
fn conversions() {
    let denied: Error = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "no").into();
    assert_eq!(denied.title, "File system error");
    assert!(denied.solution.is_some());
    let other: Error = std::io::Error::other("x").into();
    assert!(other.solution.is_none());
    let j: Error = serde_json::from_str::<u32>("x").unwrap_err().into();
    assert_eq!(j.title, "Invalid JSON");
    let y: Error = serde_yaml_ng::from_str::<u32>("[").unwrap_err().into();
    assert_eq!(y.title, "Invalid YAML");
    let z: Error = zip::ZipArchive::new(std::io::Cursor::new(b"nozip".to_vec())).unwrap_err().into();
    assert_eq!(z.title, "Zip error");
    let w: Error = walkdir::WalkDir::new("Z:/definitely/missing/kastrel").into_iter().next().unwrap().unwrap_err().into();
    assert_eq!(w.title, "File system error");
}

fn status(code: u16, body: &str) -> Error {
    ureq::Error::Status(code, ureq::Response::new(code, "X", body).unwrap()).into()
}

#[test]
fn http_errors() {
    let e = status(429, r#"{"detail":"slow down"}"#);
    assert_eq!((e.title.as_str(), e.message.as_str()), ("Too many attempts in a short period of time", "slow down"));
    assert_eq!(status(429, "").message, "Please wait a moment and try again.");
    assert_eq!(status(404, "").title, "Not found");
    let e = status(500, "boom");
    assert_eq!(e.message, "Failed with code: 500.\nboom");
    assert_eq!(status(503, r#"{"detail":"later"}"#).message, "Failed with code: 503.\nlater");
    let t: Error = ureq::get("http://").call().unwrap_err().into();
    assert_eq!(t.title, "Network error");
    assert!(t.solution.is_some());
}

#[test]
fn context_retitles() {
    let r: std::result::Result<(), std::io::Error> = Err(std::io::Error::other("inner"));
    let e = r.ctx("Outer").unwrap_err();
    assert_eq!(e.title, "Outer");
    assert_eq!(e.message, "File system error: inner");
    assert_eq!(Ok::<u8, Error>(1).ctx("x").unwrap(), 1);
}
