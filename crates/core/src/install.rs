//! Installing mods from the cache into a profile (r2modman install semantics, §4 of the spec).
use crate::deps::Combo;
use crate::ecosystem::{Ecosystem, Game, InstallRule};
use crate::fsutil::{self, children, copy_file, copy_file_or_folder, copy_folder, ensure_dir, file_name, find_child_ci};
use crate::manifest::{read_mod_list, write_mod_list, InstalledMod};
use crate::paths::Paths;
use crate::version::Version;
use crate::{yaml, Error, Result};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf, MAIN_SEPARATOR};

const BASE_PACKAGE_FILES: &[&str] = &["manifest.json", "readme.md", "icon.png"];

/// Everything an install operation needs.
pub struct Ctx<'a> {
    pub paths: &'a Paths,
    pub eco: &'a Ecosystem,
    pub game: &'a Game,
    pub profile: PathBuf,
}

impl<'a> Ctx<'a> {
    pub fn new(paths: &'a Paths, eco: &'a Ecosystem, game: &'a Game, profile_name: &str) -> Self {
        let profile = paths.profile_dir(&game.internal_folder_name, profile_name);
        Self { paths, eco, game, profile }
    }
    pub fn cache_of(&self, m: &InstalledMod) -> PathBuf {
        self.paths.package_cache(&self.game.internal_folder_name, &m.name, &m.version.to_string())
    }
    fn loader(&self) -> &str {
        &self.game.package_loader
    }
    pub fn is_modloader(&self, m: &InstalledMod) -> bool {
        self.eco.is_modloader(self.game, &m.name)
    }
}

/// Join a `/`-separated route the way Node's `path.join` does on this OS.
pub fn os_route(route: &str) -> String {
    route.split(['/', '\\']).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(&MAIN_SEPARATOR.to_string())
}

fn rel_to_path(base: &Path, rel: &str) -> PathBuf {
    let mut p = base.to_path_buf();
    for part in rel.split(['/', '\\']).filter(|s| !s.is_empty()) {
        p.push(part);
    }
    p
}

fn lower(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

// ============================================================= state files

#[derive(Debug, Default, Clone)]
pub struct ModState {
    pub files: Vec<(String, String)>, // (absolute cache source, profile-relative dest)
}

fn state_path(profile: &Path, name: &str) -> PathBuf {
    profile.join("_state").join(format!("{name}-state.yml"))
}

pub fn read_mod_state(profile: &Path, name: &str) -> Option<ModState> {
    let text = fs::read_to_string(state_path(profile, name)).ok()?;
    let v = yaml::parse(&text).ok()?;
    let files = v
        .get("files")?
        .as_array()?
        .iter()
        .filter_map(|pair| {
            let a = pair.as_array()?;
            Some((a.first()?.as_str()?.to_string(), a.get(1)?.as_str()?.to_string()))
        })
        .collect();
    Some(ModState { files })
}

fn write_mod_state(profile: &Path, name: &str, st: &ModState) -> Result<()> {
    let p = state_path(profile, name);
    ensure_dir(p.parent().unwrap())?;
    let v = json!({"modName": name, "files": st.files.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>()});
    fs::write(p, yaml::to_string(&v))?;
    Ok(())
}

fn installation_state_path(profile: &Path) -> PathBuf {
    profile.join("_state").join("installation_state.yml")
}

fn read_installation_state(profile: &Path) -> Vec<(String, String)> {
    let Ok(text) = fs::read_to_string(installation_state_path(profile)) else { return vec![] };
    let Ok(v) = yaml::parse(&text) else { return vec![] };
    v.get("currentState")
        .and_then(|c| c.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|pair| {
                    let a = pair.as_array()?;
                    Some((a.first()?.as_str()?.to_string(), a.get(1)?.as_str()?.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn write_installation_state(profile: &Path, entries: &[(String, String)]) -> Result<()> {
    let p = installation_state_path(profile);
    ensure_dir(p.parent().unwrap())?;
    let v = json!({"currentState": entries.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>()});
    fs::write(p, yaml::to_string(&v))?;
    Ok(())
}

fn add_to_state_file(profile: &Path, name: &str, relocations: &[(String, String)]) -> Result<()> {
    let mut st = read_mod_state(profile, name).unwrap_or_default();
    for (src, rel) in relocations {
        if let Some(e) = st.files.iter_mut().find(|(s, _)| s == src) {
            e.1 = rel.clone();
        } else {
            st.files.push((src.clone(), rel.clone()));
        }
    }
    write_mod_state(profile, name, &st)?;
    // override installed state: this mod now owns these files
    let mut cur = read_installation_state(profile);
    for (_, rel) in &st.files {
        if let Some(e) = cur.iter_mut().find(|(r, _)| r == rel) {
            e.1 = name.to_string();
        } else {
            cur.push((rel.clone(), name.to_string()));
        }
    }
    write_installation_state(profile, &cur)
}

fn is_file_active(profile: &Path, name: &str, rel: &str) -> bool {
    read_installation_state(profile).iter().any(|(r, o)| r == rel && o == name)
}

fn uninstall_state(profile: &Path, name: &str) -> Result<()> {
    if let Some(st) = read_mod_state(profile, name) {
        for (_, rel) in &st.files {
            let p = rel_to_path(profile, rel);
            if p.is_file() {
                fs::remove_file(&p)?;
                if let Some(parent) = p.parent() {
                    if fs::read_dir(parent).map(|mut d| d.next().is_none()).unwrap_or(false) {
                        let _ = fs::remove_dir(parent);
                    }
                }
            }
        }
        let _ = fs::remove_file(state_path(profile, name));
    }
    Ok(())
}

/// Later enabled mods in list order win overlapping state-tracked files.
pub fn resolve_conflicts(profile: &Path, mods: &[InstalledMod]) -> Result<()> {
    let mut overall: Vec<(String, String)> = vec![];
    let mut states: HashMap<String, ModState> = HashMap::new();
    for m in mods {
        let Some(st) = read_mod_state(profile, &m.name) else { continue };
        for (_, rel) in &st.files {
            let key = if m.enabled { rel.clone() } else { format!("{rel}.manager.disabled") };
            if let Some(e) = overall.iter_mut().find(|(k, _)| *k == key) {
                e.1 = m.name.clone();
            } else {
                overall.push((key, m.name.clone()));
            }
        }
        states.insert(m.name.clone(), st);
    }
    let current: HashMap<String, String> = read_installation_state(profile).into_iter().collect();
    for (file, owner) in &overall {
        let target = rel_to_path(profile, file);
        let copy = current.get(file) != Some(owner) || !target.exists();
        if !copy {
            continue;
        }
        if let Some(st) = states.get(owner) {
            if let Some((src, _)) = st.files.iter().find(|(_, r)| r == file) {
                if Path::new(src).exists() {
                    if target.exists() {
                        fs::remove_file(&target)?;
                    }
                    copy_file(Path::new(src), &target)?;
                }
            }
        }
    }
    if !overall.is_empty() || installation_state_path(profile).exists() {
        write_installation_state(profile, &overall)?;
    }
    Ok(())
}

// ============================================================= rename enable/disable

fn disable_by_renaming(dir: &Path) -> Result<()> {
    for f in fsutil::recursive_files(dir) {
        if !lower(&f).ends_with(".old") {
            let mut n = f.clone().into_os_string();
            n.push(".old");
            fs::rename(&f, n)?;
        }
    }
    Ok(())
}

fn enable_by_renaming(dir: &Path) -> Result<()> {
    for f in fsutil::recursive_files(dir) {
        if lower(&f).ends_with(".old") {
            let s = f.to_string_lossy();
            fs::rename(&f, &s[..s.len() - 4])?;
        }
    }
    Ok(())
}

// ============================================================= install rules

#[derive(Debug, Clone)]
struct FlatRule {
    route: String,
    tracking: String,
    exts: Vec<String>,
    default: bool,
}

fn flatten(rules: &[InstallRule]) -> Vec<FlatRule> {
    fn go(rules: &[InstallRule], parent: Option<&str>, out: &mut Vec<FlatRule>) {
        for r in rules {
            let route = match parent {
                None => r.route.clone(),
                Some(p) => os_route(&format!("{p}/{}", r.route)),
            };
            out.push(FlatRule {
                route: route.clone(),
                tracking: r.tracking_method.clone(),
                exts: r.default_file_extensions.clone(),
                default: r.is_default_location,
            });
            go(&r.sub_routes, Some(&route), out);
        }
    }
    let mut out = vec![];
    go(rules, None, &mut out);
    out
}

fn route_basename(route: &str) -> &str {
    route.rsplit(['/', '\\']).next().unwrap_or(route)
}

/// (rule index, source path) assignments for a package directory.
fn classify(dir: &Path, rules: &[FlatRule], out: &mut Vec<(usize, PathBuf)>) {
    for child in children(dir) {
        let name_l = file_name(&child).to_lowercase();
        if child.is_file() {
            let mut best: Option<(usize, usize)> = None; // (rule, ext len)
            for (i, r) in rules.iter().enumerate() {
                if let Some(ext) = r.exts.iter().find(|e| name_l.ends_with(&e.to_lowercase())) {
                    // ties -> later rule (reduce semantics)
                    if best.map(|(_, l)| ext.len() >= l).unwrap_or(true) {
                        best = Some((i, ext.len()));
                    }
                }
            }
            let rule = best.map(|b| b.0).or_else(|| rules.iter().position(|r| r.default));
            if let Some(i) = rule {
                out.push((i, child));
            }
        } else if child.is_dir() {
            let cands: Vec<usize> =
                (0..rules.len()).filter(|&i| route_basename(&rules[i].route).to_lowercase() == name_l).collect();
            match cands.len() {
                0 => classify(&child, rules, out),
                1 => out.push((cands[0], child)),
                _ => {
                    let dir_parts: Vec<String> =
                        child.components().rev().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
                    let mut best = cands[0];
                    let mut best_score = -1i32;
                    for &c in &cands {
                        let rp: Vec<String> =
                            rules[c].route.split(['/', '\\']).rev().map(|s| s.to_lowercase()).collect();
                        let score = dir_parts.iter().zip(rp.iter()).take_while(|(a, b)| a == b).count() as i32;
                        if score > best_score {
                            best_score = score;
                            best = c;
                        }
                    }
                    out.push((best, child));
                }
            }
        }
    }
}

fn zip_dir(src: &Path, dst: &Path) -> Result<()> {
    ensure_dir(dst.parent().unwrap())?;
    let f = fs::File::create(dst)?;
    let mut zw = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for file in fsutil::recursive_files(src) {
        let rel = fsutil::relative(src, &file).to_string_lossy().replace('\\', "/");
        zw.start_file(rel, opts)?;
        let mut r = fs::File::open(&file)?;
        std::io::copy(&mut r, &mut zw)?;
    }
    zw.finish()?;
    Ok(())
}

fn install_rule_plugin(ctx: &Ctx, m: &InstalledMod, pkg: &Path, rules_src: &[InstallRule], exclusions: &[String]) -> Result<()> {
    let rules = flatten(rules_src);
    let mut assigned = vec![];
    classify(pkg, &rules, &mut assigned);
    let mut relocations: Vec<(String, String)> = vec![];
    let mut zipped: Vec<usize> = vec![];
    for (ri, src) in assigned {
        let rule = &rules[ri];
        let rule_dir = rel_to_path(&ctx.profile, &rule.route);
        match rule.tracking.as_str() {
            "subdir" | "none" => {
                let dest = if rule.tracking == "subdir" { rule_dir.join(&m.name) } else { rule_dir.clone() };
                ensure_dir(&dest)?;
                if src.is_file() {
                    copy_file(&src, &dest.join(file_name(&src)))?;
                } else {
                    for c in children(&src) {
                        copy_file_or_folder(&c, &dest.join(file_name(&c)))?;
                    }
                }
            }
            "subdir-no-flatten" => {
                let dest = rule_dir.join(&m.name);
                ensure_dir(&dest)?;
                if src.is_file() {
                    copy_file(&src, &dest.join(fsutil::relative(pkg, &src)))?;
                } else {
                    for c in children(&src) {
                        copy_file_or_folder(&c, &dest.join(file_name(&c)))?;
                    }
                }
            }
            "package-zip" => {
                if !zipped.contains(&ri) {
                    zipped.push(ri);
                    zip_dir(pkg, &rule_dir.join(format!("{}.ts.zip", m.name)))?;
                }
            }
            "state" => {
                let base_l = file_name(&src).to_lowercase();
                if exclusions.iter().any(|e| e.to_lowercase() == base_l) {
                    continue;
                }
                if src.is_file() {
                    relocations.push((
                        src.to_string_lossy().into_owned(),
                        os_route(&format!("{}/{}", rule.route, file_name(&src))),
                    ));
                } else {
                    for sub in fsutil::recursive_files(&src) {
                        let rel = fsutil::relative(&src, &sub).to_string_lossy().into_owned();
                        if exclusions.iter().any(|e| e.to_lowercase() == rel.to_lowercase()) {
                            continue;
                        }
                        relocations.push((sub.to_string_lossy().into_owned(), os_route(&format!("{}/{}", rule.route, rel))));
                    }
                }
            }
            _ => {}
        }
    }
    if !relocations.is_empty() {
        for (src, rel) in &relocations {
            copy_file(Path::new(src), &rel_to_path(&ctx.profile, rel))?;
        }
        add_to_state_file(&ctx.profile, &m.name, &relocations)?;
    }
    Ok(())
}

fn uninstall_rule_plugin(ctx: &Ctx, m: &InstalledMod, rules_src: &[InstallRule]) -> Result<()> {
    uninstall_state(&ctx.profile, &m.name)?;
    let rules = flatten(rules_src);
    for r in &rules {
        let dir = rel_to_path(&ctx.profile, &r.route);
        match r.tracking.as_str() {
            "subdir" | "subdir-no-flatten" => {
                let target = dir.join(&m.name);
                if target.is_dir() {
                    fs::remove_dir_all(&target)?;
                }
            }
            "package-zip" => fsutil::remove_file_if_exists(&dir.join(format!("{}.ts.zip", m.name)))?,
            _ => {}
        }
    }
    // legacy r2modman search: BepInEx/*/<name>, shimloader/*/<name>, UMM/*/<name> (config folders excluded)
    for root in ["BepInEx", "shimloader", "UMM"] {
        let r = ctx.profile.join(root);
        for sub in children(&r).into_iter().filter(|p| p.is_dir()) {
            if file_name(&sub).eq_ignore_ascii_case("config") || file_name(&sub).eq_ignore_ascii_case("cfg") {
                continue;
            }
            let t = sub.join(&m.name);
            if t.is_dir() {
                fs::remove_dir_all(&t)?;
            }
        }
    }
    Ok(())
}

fn mode_rule_plugin(ctx: &Ctx, m: &InstalledMod, rules_src: &[InstallRule], enable: bool) -> Result<()> {
    for r in flatten(rules_src) {
        if r.tracking == "subdir" || r.tracking == "subdir-no-flatten" {
            let dir = rel_to_path(&ctx.profile, &r.route).join(&m.name);
            if dir.is_dir() {
                if enable { enable_by_renaming(&dir)? } else { disable_by_renaming(&dir)? }
            }
        }
    }
    mode_state(ctx, m, enable)
}

fn mode_state(ctx: &Ctx, m: &InstalledMod, enable: bool) -> Result<()> {
    let Some(st) = read_mod_state(&ctx.profile, &m.name) else { return Ok(()) };
    for (src, rel) in &st.files {
        if !is_file_active(&ctx.profile, &m.name, rel) {
            continue;
        }
        let p = rel_to_path(&ctx.profile, rel);
        if p.exists() {
            fs::remove_file(&p)?;
        }
        if enable && Path::new(src).exists() {
            copy_file(Path::new(src), &p)?;
        }
    }
    Ok(())
}

// ============================================================= loader installers

fn uninstall_root_files(ctx: &Ctx) -> Result<()> {
    for c in children(&ctx.profile) {
        if c.is_file() && !file_name(&c).eq_ignore_ascii_case("mods.yml") {
            fs::remove_file(&c)?;
        }
    }
    Ok(())
}

fn copy_root_items(src_root: &Path, profile: &Path, case_sensitive_base: bool) -> Result<()> {
    for c in children(src_root) {
        let n = file_name(&c);
        let is_base = if case_sensitive_base {
            BASE_PACKAGE_FILES.contains(&n.as_str())
        } else {
            BASE_PACKAGE_FILES.contains(&n.to_lowercase().as_str())
        };
        if !is_base {
            copy_file_or_folder(&c, &profile.join(&n))?;
        }
    }
    Ok(())
}

fn loader_root(ctx: &Ctx, m: &InstalledMod, pkg: &Path, required_loader: Option<&str>) -> Result<PathBuf> {
    let mapping = ctx.eco.modloader_for(ctx.game, &m.name);
    if let Some(req) = required_loader {
        if mapping.as_ref().map(|x| x.loader.as_str()) != Some(req) {
            return Err(Error::msg(format!("{} is not a {req} package", m.name)));
        }
    }
    Ok(match mapping {
        Some(mp) if !mp.root_folder.trim().is_empty() => pkg.join(&mp.root_folder),
        _ => pkg.to_path_buf(),
    })
}

fn copy_if_exists(src: &Path, dst: &Path) -> Result<()> {
    if src.exists() {
        copy_file_or_folder(src, dst)?;
    }
    Ok(())
}

fn install_loader(ctx: &Ctx, m: &InstalledMod, pkg: &Path) -> Result<()> {
    let p = &ctx.profile;
    match ctx.loader() {
        "bepinex" | "bepisloader" => copy_root_items(&loader_root(ctx, m, pkg, None)?, p, false),
        "northstar" => copy_root_items(&loader_root(ctx, m, pkg, Some("northstar"))?, p, false),
        "return-of-modding" => copy_root_items(&loader_root(ctx, m, pkg, Some("return-of-modding"))?, p, true),
        "melonloader" => copy_root_items(pkg, p, false),
        "godotml" => {
            for x in ["mod_loader", "JSON_Schema_Validator"] {
                copy_if_exists(&pkg.join("addons").join(x), &p.join("addons").join(x))?;
            }
            Ok(())
        }
        "shimloader" => {
            copy_if_exists(&pkg.join("dwmapi.dll"), &p.join("dwmapi.dll"))?;
            let ue = pkg.join("UE4SS");
            if let Some(f) = find_child_ci(&ue, "ue4ss.dll") {
                copy_file(&f, &p.join("ue4ss.dll"))?;
            }
            if let Some(f) = find_child_ci(&ue, "UE4SS-settings.ini") {
                copy_file(&f, &p.join("UE4SS-settings.ini"))?;
            }
            let mods = ue.join("Mods");
            for f in fsutil::recursive_files(&mods) {
                copy_file(&f, &p.join("shimloader").join("mod").join(fsutil::relative(&mods, &f)))?;
            }
            ensure_dir(&p.join("shimloader").join("cfg"))
        }
        "lovely" => {
            let mut rel = vec![];
            for dll in ["version.dll", "winmm.dll"] {
                let s = pkg.join(dll);
                if s.exists() {
                    copy_file(&s, &p.join(dll))?;
                    rel.push((s.to_string_lossy().into_owned(), dll.to_string()));
                }
            }
            let lov = pkg.join("lovely");
            for f in fsutil::recursive_files(&lov) {
                let r = os_route(&format!("mods/lovely/{}", fsutil::relative(&lov, &f).to_string_lossy()));
                copy_file(&f, &rel_to_path(p, &r))?;
                rel.push((f.to_string_lossy().into_owned(), r));
            }
            add_to_state_file(p, &m.name, &rel)
        }
        "gdweave" => {
            let root = loader_root(ctx, m, pkg, Some("gdweave"))?;
            copy_if_exists(&root.join("winmm.dll"), &p.join("winmm.dll"))?;
            copy_if_exists(&root.join("GDWeave"), &p.join("GDWeave"))
        }
        "gdpatch" => {
            for f in ["winmm.dll", "libgdpatch_loader.so", "libgdpatch_loader.dylib"] {
                copy_if_exists(&pkg.join(f), &p.join(f))?;
            }
            Ok(())
        }
        "mio" => {
            let root = loader_root(ctx, m, pkg, None)?;
            copy_if_exists(&root.join("winhttp.dll"), &p.join("winhttp.dll"))?;
            copy_if_exists(&root.join("mio-mod-loader"), &p.join("mio-mod-loader"))
        }
        "recursive-melonloader" => {
            if m.version < Version::new(0, 7, 0) {
                return Err(Error::msg("MelonLoader v0.7.0 or above is required"));
            }
            for x in ["MelonLoader", "version.dll", "winhttp.dll"] {
                copy_if_exists(&pkg.join(x), &p.join(x))?;
            }
            Ok(())
        }
        "rivet" => {
            for x in ["version.dll", "Rivet.ini", "Rivet"] {
                copy_if_exists(&pkg.join("RivetPack").join(x), &p.join(x))?;
            }
            Ok(())
        }
        "umm" => {
            for x in ["UMM/Core", "doorstop_config.ini", "winhttp.dll", ".doorstop_version", "doorstop_libs", "run_umm.sh"] {
                copy_if_exists(&rel_to_path(pkg, x), &rel_to_path(p, x))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn uninstall_loader(ctx: &Ctx, m: &InstalledMod) -> Result<()> {
    let p = &ctx.profile;
    let rm = |x: &str| -> Result<()> {
        let t = rel_to_path(p, x);
        if t.is_dir() {
            fs::remove_dir_all(&t)?;
        } else if t.is_file() {
            fs::remove_file(&t)?;
        }
        Ok(())
    };
    match ctx.loader() {
        "bepisloader" => Ok(()),
        "bepinex" | "northstar" | "melonloader" | "godotml" | "shimloader" | "return-of-modding" => uninstall_root_files(ctx),
        "lovely" => {
            uninstall_state(p, &m.name)?;
            rm("version.dll")?;
            rm("winmm.dll")
        }
        "gdweave" => {
            rm("winmm.dll")?;
            rm("GDWeave/core")
        }
        "gdpatch" => {
            for f in ["winmm.dll", "libgdpatch_loader.so", "libgdpatch_loader.dylib"] {
                rm(f)?;
            }
            Ok(())
        }
        "mio" => {
            rm("winhttp.dll")?;
            rm("mio-mod-loader")
        }
        "recursive-melonloader" => {
            for x in ["MelonLoader", "version.dll", "winhttp.dll"] {
                rm(x)?;
            }
            Ok(())
        }
        "rivet" => {
            rm("version.dll")?;
            rm("Rivet.ini")?;
            for c in children(&p.join("Rivet")) {
                if !file_name(&c).eq_ignore_ascii_case("Mods") {
                    if c.is_dir() { fs::remove_dir_all(&c)? } else { fs::remove_file(&c)? }
                }
            }
            Ok(())
        }
        "umm" => {
            for x in ["UMM/Core", "doorstop_config.ini", "winhttp.dll", ".doorstop_version", "doorstop_libs", "run_umm.sh"] {
                rm(x)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

// ============================================================= plugin installers (non-rule loaders)

fn rom_rules() -> Vec<InstallRule> {
    ["plugins", "plugins_data", "config"]
        .iter()
        .enumerate()
        .map(|(i, r)| InstallRule {
            route: os_route(&format!("ReturnOfModding/{r}")),
            tracking_method: "subdir-no-flatten".into(),
            sub_routes: vec![],
            default_file_extensions: vec![],
            is_default_location: i == 0,
        })
        .collect()
}

/// First folder (root first, then DFS) containing `marker`; `skip_root` ignores the package root.
fn find_folder_with(pkg: &Path, marker: &str, skip_root: bool) -> Option<PathBuf> {
    if !skip_root && pkg.join(marker).is_file() {
        return Some(pkg.to_path_buf());
    }
    for c in children(pkg).into_iter().filter(|c| c.is_dir()) {
        if c.join(marker).is_file() {
            return Some(c);
        }
        if let Some(f) = find_folder_with(&c, marker, true) {
            return Some(f);
        }
    }
    None
}

fn install_plugin(ctx: &Ctx, m: &InstalledMod, pkg: &Path) -> Result<()> {
    let p = &ctx.profile;
    match ctx.loader() {
        "none" => {
            for c in children(pkg) {
                copy_file_or_folder(&c, &p.join("mods").join(&m.name).join(file_name(&c)))?;
            }
            Ok(())
        }
        "lovely" => {
            let mut rel = vec![];
            for f in fsutil::recursive_files(pkg) {
                let r = os_route(&format!("mods/{}/{}", m.name, fsutil::relative(pkg, &f).to_string_lossy()));
                copy_file(&f, &rel_to_path(p, &r))?;
                rel.push((f.to_string_lossy().into_owned(), r));
            }
            add_to_state_file(p, &m.name, &rel)
        }
        "return-of-modding" => install_rule_plugin(ctx, m, pkg, &rom_rules(), &[]),
        "gdweave" => match find_folder_with(pkg, "manifest.json", true) {
            Some(f) => copy_folder(&f, &p.join("GDWeave").join("mods").join(&m.name)),
            None => Ok(()),
        },
        "gdpatch" => match find_folder_with(pkg, "gdpatch_mod.toml", false) {
            Some(f) => copy_folder(&f, &p.join("GDPatch").join("mods").join(&m.name)),
            None => Ok(()),
        },
        "mio" => match find_folder_with(pkg, "mod.json", false) {
            Some(f) => copy_folder(&f, &p.join("mods").join(&m.name)),
            None => Ok(()),
        },
        "recursive-melonloader" => {
            for c in children(pkg) {
                let n = file_name(&c);
                if n == "UserData" {
                    copy_folder(&c, &p.join("UserData").join(&m.name))?;
                } else {
                    copy_file_or_folder(&c, &p.join("Mods").join(&m.name).join(&n))?;
                }
            }
            Ok(())
        }
        "rivet" => {
            for c in children(pkg) {
                copy_file_or_folder(&c, &p.join("Rivet").join("Mods").join(&m.name).join(file_name(&c)))?;
            }
            Ok(())
        }
        _ => install_rule_plugin(ctx, m, pkg, &ctx.game.install_rules, &ctx.game.relative_file_exclusions),
    }
}

fn plugin_dirs(ctx: &Ctx, m: &InstalledMod) -> Vec<PathBuf> {
    let p = &ctx.profile;
    match ctx.loader() {
        "none" => vec![p.join("mods").join(&m.name)],
        "gdweave" => vec![p.join("GDWeave").join("mods").join(&m.name)],
        "gdpatch" => vec![p.join("GDPatch").join("mods").join(&m.name)],
        "mio" => vec![p.join("mods").join(&m.name)],
        "recursive-melonloader" => vec![p.join("Mods").join(&m.name), p.join("UserData").join(&m.name)],
        "rivet" => vec![p.join("Rivet").join("Mods").join(&m.name)],
        _ => vec![],
    }
}

fn uninstall_plugin(ctx: &Ctx, m: &InstalledMod) -> Result<()> {
    let p = &ctx.profile;
    match ctx.loader() {
        "lovely" => uninstall_state(p, &m.name),
        "return-of-modding" => {
            fsutil::remove_dir_if_exists(&p.join("ReturnOfModding").join("plugins").join(&m.name))?;
            let data = p.join("ReturnOfModding").join("plugins_data").join(&m.name);
            let mut has_cache = false;
            for c in children(&data) {
                if c.is_dir() && file_name(&c).eq_ignore_ascii_case("cache") {
                    has_cache = true;
                } else if c.is_dir() {
                    fs::remove_dir_all(&c)?;
                } else {
                    fs::remove_file(&c)?;
                }
            }
            if !has_cache {
                fsutil::remove_dir_if_exists(&data)?;
            }
            Ok(())
        }
        "none" | "gdweave" | "gdpatch" | "mio" | "recursive-melonloader" | "rivet" => {
            for d in plugin_dirs(ctx, m) {
                fsutil::remove_dir_if_exists(&d)?;
            }
            Ok(())
        }
        _ => uninstall_rule_plugin(ctx, m, &ctx.game.install_rules),
    }
}

fn mode_plugin(ctx: &Ctx, m: &InstalledMod, enable: bool) -> Result<()> {
    let p = &ctx.profile;
    match ctx.loader() {
        "lovely" => mode_state(ctx, m, enable),
        "return-of-modding" => mode_rule_plugin(ctx, m, &rom_rules(), enable),
        "gdpatch" => {
            let marker = p.join("GDPatch").join("mods").join(&m.name).join("gdpatch_disabled");
            if enable {
                fsutil::remove_file_if_exists(&marker)
            } else {
                ensure_dir(marker.parent().unwrap())?;
                fs::write(marker, "")?;
                Ok(())
            }
        }
        "none" | "gdweave" | "mio" | "rivet" => {
            for d in plugin_dirs(ctx, m) {
                if d.is_dir() {
                    if enable { enable_by_renaming(&d)? } else { disable_by_renaming(&d)? }
                }
            }
            Ok(())
        }
        "recursive-melonloader" => {
            let d = p.join("Mods").join(&m.name);
            if d.is_dir() {
                if enable { enable_by_renaming(&d)? } else { disable_by_renaming(&d)? }
            }
            Ok(())
        }
        _ => mode_rule_plugin(ctx, m, &ctx.game.install_rules, enable),
    }
}

// ============================================================= public API

pub fn install_mod(ctx: &Ctx, m: &InstalledMod) -> Result<()> {
    let pkg = ctx.cache_of(m);
    if !pkg.is_dir() {
        return Err(Error::new(
            format!("Failed to install mod [{}] to profile", m.name),
            "The mod is not in the download cache.",
        ));
    }
    ensure_dir(&ctx.profile)?;
    let r = if ctx.is_modloader(m) { install_loader(ctx, m, &pkg) } else { install_plugin(ctx, m, &pkg) };
    r.map_err(|e| Error::new(format!("Failed to install mod [{}] to profile", m.name), e.message))
}

pub fn uninstall_mod(ctx: &Ctx, m: &InstalledMod) -> Result<()> {
    let r = if ctx.is_modloader(m) { uninstall_loader(ctx, m) } else { uninstall_plugin(ctx, m) };
    r.map_err(|e| {
        Error::new(format!("Failed to remove files of {}", m.name), e.message)
            .with_solution("Is the game still running? If so, close it and try again.")
    })
}

/// Toggle a mod on disk (does not save mods.yml). Loaders cannot be toggled.
pub fn set_enabled(ctx: &Ctx, m: &InstalledMod, enable: bool) -> Result<()> {
    if ctx.is_modloader(m) || m.enabled == enable {
        return Ok(());
    }
    mode_plugin(ctx, m, enable).map_err(|e| {
        Error::new(format!("Failed to {} {}", if enable { "enable" } else { "disable" }, m.name), e.message)
            .with_solution("Is the game still running? If so, close it and try again.")
    })
}

/// Build the mods.yml entry for an online package version.
pub fn manifest_from_combo(c: &Combo) -> InstalledMod {
    InstalledMod {
        manifest_version: 1,
        name: c.package.full_name.clone(),
        author_name: c.package.owner.clone(),
        website_url: c.package.package_url.clone(),
        display_name: c.package.name.clone(),
        description: c.package.description_of(&c.version).to_string(),
        dependencies: c.version.dependencies.clone(),
        version: Version::parse(&c.version.version_number),
        ..Default::default()
    }
}

/// r2modman's `installModsToProfile`: (re)install every combo, keeping list position and
/// disabled state; always saves mods.yml (even after an error).
pub fn install_combos(
    ctx: &Ctx,
    combos: &[Combo],
    disabled_override: Option<&[String]>,
    progress: &dyn Fn(usize, usize, &str),
) -> Result<Vec<InstalledMod>> {
    let mut mods = read_mod_list(&ctx.profile)?;
    let installed: Vec<String> = mods.iter().map(|m| m.dependency_string()).collect();
    let disabled: Vec<String> = match disabled_override {
        Some(d) => d.to_vec(),
        None => mods.iter().filter(|m| !m.enabled).map(|m| m.name.clone()).collect(),
    };
    let mut err = None;
    for (i, c) in combos.iter().enumerate() {
        progress(i, combos.len(), &c.package.name);
        let mut m = manifest_from_combo(c);
        if ctx.paths.online_marker(&ctx.game.internal_folder_name, &c.dependency_string()).exists() {
            m.online_source = true;
        }
        if installed.contains(&m.dependency_string()) {
            continue;
        }
        let pos = mods.iter().position(|x| x.name == m.name);
        let r = (|| -> Result<()> {
            if let Some(i) = pos {
                let old = mods[i].clone();
                uninstall_mod(ctx, &old)?;
            } else {
                uninstall_mod(ctx, &m)?;
            }
            install_mod(ctx, &m)?;
            Ok(())
        })();
        if let Err(e) = r {
            err = Some(e);
            break;
        }
        if let Some(i) = pos {
            m.trusted_package = false;
            mods[i] = m.clone();
        } else {
            mods.push(m.clone());
        }
        let idx = pos.unwrap_or(mods.len() - 1);
        if disabled.contains(&m.name) {
            if let Err(e) = mode_plugin(ctx, &mods[idx], false) {
                err = Some(e);
            }
            mods[idx].enabled = false;
        }
        mods[idx].installed_at_time = chrono::Utc::now().timestamp_millis();
        if err.is_some() {
            break;
        }
    }
    progress(combos.len(), combos.len(), "");
    write_mod_list(&ctx.profile, &mods)?;
    if let Some(e) = err {
        return Err(e);
    }
    Ok(mods)
}

/// Uninstall mods (by name) and save the list. Cache is kept.
pub fn uninstall_names(ctx: &Ctx, names: &[String]) -> Result<Vec<InstalledMod>> {
    let mut mods = read_mod_list(&ctx.profile)?;
    let mut err = None;
    for n in names {
        if let Some(i) = mods.iter().position(|m| &m.name == n) {
            if let Err(e) = uninstall_mod(ctx, &mods[i]) {
                err = Some(e);
                break;
            }
            mods.remove(i);
        }
    }
    write_mod_list(&ctx.profile, &mods)?;
    resolve_conflicts(&ctx.profile, &mods)?;
    if let Some(e) = err {
        return Err(e);
    }
    Ok(mods)
}

/// Enable/disable mods (by name) and save the list.
pub fn set_enabled_names(ctx: &Ctx, names: &[String], enable: bool) -> Result<Vec<InstalledMod>> {
    let mut mods = read_mod_list(&ctx.profile)?;
    let mut err = None;
    for n in names {
        if let Some(i) = mods.iter().position(|m| &m.name == n) {
            if ctx.is_modloader(&mods[i]) {
                continue;
            }
            if let Err(e) = set_enabled(ctx, &mods[i], enable) {
                err = Some(e);
                break;
            }
            mods[i].enabled = enable;
        }
    }
    write_mod_list(&ctx.profile, &mods)?;
    resolve_conflicts(&ctx.profile, &mods)?;
    if let Some(e) = err {
        return Err(e);
    }
    Ok(mods)
}

/// Save a new order (names in desired order) and re-resolve conflicts.
pub fn reorder(ctx: &Ctx, order: &[String]) -> Result<Vec<InstalledMod>> {
    let mods = read_mod_list(&ctx.profile)?;
    let mut by_name: BTreeMap<String, InstalledMod> = mods.iter().map(|m| (m.name.clone(), m.clone())).collect();
    let mut out = vec![];
    for n in order {
        if let Some(m) = by_name.remove(n) {
            out.push(m);
        }
    }
    // keep anything not mentioned at its relative end
    for m in mods {
        if by_name.contains_key(&m.name) {
            out.push(m);
        }
    }
    write_mod_list(&ctx.profile, &out)?;
    resolve_conflicts(&ctx.profile, &out)?;
    Ok(out)
}

/// Mark a mod as trusted (concerning-package review).
pub fn set_trusted(ctx: &Ctx, name: &str) -> Result<Vec<InstalledMod>> {
    let mut mods = read_mod_list(&ctx.profile)?;
    for m in &mut mods {
        if m.name == name {
            m.trusted_package = true;
        }
    }
    write_mod_list(&ctx.profile, &mods)?;
    Ok(mods)
}

/// Icon for an installed mod: profile plugin folder, then cache.
pub fn icon_path(ctx: &Ctx, m: &InstalledMod) -> Option<PathBuf> {
    let a = ctx.profile.join("BepInEx").join("plugins").join(&m.name).join("icon.png");
    if a.is_file() {
        return Some(a);
    }
    let b = ctx.cache_of(m).join("icon.png");
    b.is_file().then_some(b)
}

#[cfg(test)]
#[path = "tests/install.rs"]
mod tests;
