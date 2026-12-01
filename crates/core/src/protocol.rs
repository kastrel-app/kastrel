//! `ror2mm://` links ("Install with Mod Manager" on Thunderstore).

/// `ror2mm://v1/install/thunderstore.io/Owner/Name/1.0.0/` -> `Owner-Name-1.0.0`
pub fn parse(url: &str) -> Option<String> {
    // ASCII only: the offset found in `lower` must be the same in `url`
    let lower = url.to_ascii_lowercase();
    let start = lower.find("ror2mm://")?;
    let rest = &url[start + "ror2mm://".len()..];
    let rest = rest.strip_prefix("v1/install/")?;
    let slash = rest.find('/')?;
    let host = &rest[..slash];
    if !host.to_lowercase().ends_with("thunderstore.io") {
        return None;
    }
    let path = rest[slash + 1..].trim_end_matches('/');
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() < 3 {
        return None;
    }
    Some(parts.join("-"))
}

/// Register this executable as handler for `ror2mm://` (current user).
#[cfg(windows)]
pub fn register(exe: &std::path::Path) -> std::io::Result<()> {
    use winreg::enums::*;
    if crate::sandbox::active() {
        return Ok(());
    }
    let hkcu = winreg::RegKey::predef(HKEY_CURRENT_USER);
    for (path, name, value) in register_values(exe) {
        let (key, _) = hkcu.create_subkey(path)?;
        key.set_value(name, &value)?;
    }
    Ok(())
}

/// What [`register`] writes below `HKEY_CURRENT_USER`: (key, value name, value).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn register_values(exe: &std::path::Path) -> Vec<(&'static str, &'static str, String)> {
    vec![
        (r"Software\Classes\ror2mm", "", "URL:ror2mm Protocol".into()),
        (r"Software\Classes\ror2mm", "URL Protocol", String::new()),
        (r"Software\Classes\ror2mm\DefaultIcon", "", format!("\"{}\",0", exe.display())),
        (r"Software\Classes\ror2mm\shell\open\command", "", format!("\"{}\" \"%1\"", exe.display())),
    ]
}

#[cfg(windows)]
pub fn registered_command() -> Option<String> {
    use winreg::enums::*;
    winreg::RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Classes\ror2mm\shell\open\command")
        .ok()?
        .get_value::<String, _>("")
        .ok()
}

#[cfg(not(windows))]
pub fn register(_exe: &std::path::Path) -> std::io::Result<()> {
    Ok(())
}
#[cfg(not(windows))]
pub fn registered_command() -> Option<String> {
    None
}

#[cfg(test)]
#[path = "tests/protocol.rs"]
mod tests;
