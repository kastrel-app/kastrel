//! Dependency resolution (online) and dependant/dependency lookup (installed).
use crate::manifest::InstalledMod;
use crate::thunderstore::{Package, PackageList, PackageVersion};
use crate::version::{split_dependency, Version};
use std::collections::HashSet;
use std::sync::Arc;

/// A package + concrete version to download/install.
#[derive(Debug, Clone)]
pub struct Combo {
    pub package: Arc<Package>,
    pub version: PackageVersion,
}

impl Combo {
    pub fn dependency_string(&self) -> String {
        format!("{}-{}", self.package.full_name, self.version.version_number)
    }
    pub fn latest(package: &Arc<Package>) -> Self {
        Self { package: package.clone(), version: package.latest().clone() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallMode {
    /// Install one specific version; deps at latest (or exact for modpacks); installed deps untouched.
    Specific,
    /// Update all: latest versions everywhere.
    UpdateAll,
}

/// Resolve dependency strings to combos. Unknown packages/versions are dropped.
pub fn lookup(list: &PackageList, deps: &[String], use_latest: bool) -> (Vec<Combo>, Vec<String>) {
    let mut found = vec![];
    let mut unknown = vec![];
    for d in deps {
        let Some((name, ver)) = split_dependency(d) else {
            unknown.push(d.clone());
            continue;
        };
        let Some(pkg) = list.get(&name) else {
            unknown.push(d.clone());
            continue;
        };
        let v = if use_latest { Some(pkg.latest()) } else { pkg.version(&ver) };
        match v {
            Some(v) => found.push(Combo { package: pkg.clone(), version: v.clone() }),
            None => unknown.push(d.clone()),
        }
    }
    (found, unknown)
}

fn build_set(list: &PackageList, version: &PackageVersion, out: &mut Vec<Combo>, exact: bool) {
    let (deps, _) = lookup(list, &version.dependencies, !exact);
    let mut new = vec![];
    for d in deps {
        if out.iter().any(|o| o.package.full_name == d.package.full_name) {
            continue;
        }
        out.push(d.clone());
        new.push(d);
    }
    for n in new {
        build_set(list, &n.version, out, exact);
    }
}

/// Full install list for `combos` (+ transitive deps), dependencies first.
pub fn full_dependency_list(
    list: &PackageList,
    combos: &[Combo],
    installed: &[InstalledMod],
    mode: InstallMode,
) -> Vec<Combo> {
    let mut results: Vec<Combo> = combos.to_vec();
    for combo in combos {
        let modpack = combo.package.is_modpack();
        let exact = mode == InstallMode::Specific && modpack;
        let mut deps = vec![];
        build_set(list, &combo.version, &mut deps, exact);
        if mode == InstallMode::Specific && !modpack {
            deps.retain(|d| !installed.iter().any(|i| i.name == d.package.full_name));
        }
        for d in deps {
            if !results.iter().any(|r| r.package.full_name == d.package.full_name) {
                results.push(d);
            }
        }
    }
    topo_sort(results)
}

/// Dependencies before dependants (stable otherwise).
fn topo_sort(items: Vec<Combo>) -> Vec<Combo> {
    let names: Vec<String> = items.iter().map(|c| c.package.full_name.clone()).collect();
    let mut done: HashSet<usize> = HashSet::new();
    let mut out = vec![];
    fn visit(i: usize, items: &[Combo], names: &[String], done: &mut HashSet<usize>, stack: &mut HashSet<usize>, out: &mut Vec<Combo>) {
        if done.contains(&i) || stack.contains(&i) {
            return;
        }
        stack.insert(i);
        for d in &items[i].version.dependencies {
            let n = crate::version::dependency_name(d);
            if let Some(j) = names.iter().position(|x| x == n) {
                visit(j, items, names, done, stack, out);
            }
        }
        stack.remove(&i);
        done.insert(i);
        out.push(items[i].clone());
    }
    let mut stack = HashSet::new();
    for i in 0..items.len() {
        visit(i, &items, &names, &mut done, &mut stack, &mut out);
    }
    out
}

/// Installed mods depending (transitively) on `m` (prefix matching like r2modman).
pub fn dependants<'a>(m: &InstalledMod, all: &'a [InstalledMod]) -> Vec<&'a InstalledMod> {
    let mut out: Vec<&InstalledMod> = vec![];
    let mut queue = vec![m.name.clone()];
    while let Some(name) = queue.pop() {
        let prefix = format!("{name}-");
        for other in all {
            if other.name == m.name || out.iter().any(|o| o.name == other.name) {
                continue;
            }
            if other.dependencies.iter().any(|d| d.starts_with(&prefix)) {
                out.push(other);
                queue.push(other.name.clone());
            }
        }
    }
    out
}

/// Installed mods that `m` depends on (transitively).
pub fn dependencies<'a>(m: &InstalledMod, all: &'a [InstalledMod]) -> Vec<&'a InstalledMod> {
    let mut out: Vec<&InstalledMod> = vec![];
    let mut queue: Vec<&InstalledMod> = vec![m];
    while let Some(cur) = queue.pop() {
        for other in all {
            if other.name == m.name || out.iter().any(|o| o.name == other.name) {
                continue;
            }
            let prefix = format!("{}-", other.name);
            if cur.dependencies.iter().any(|d| d.starts_with(&prefix)) {
                out.push(other);
                queue.push(other);
            }
        }
    }
    out
}

#[derive(Debug, Clone, Default)]
pub struct DependencyIssues {
    pub missing: Vec<String>,
    pub disabled: Vec<String>,
}

pub fn issues(m: &InstalledMod, all: &[InstalledMod]) -> DependencyIssues {
    let mut out = DependencyIssues::default();
    for d in &m.dependencies {
        let n = crate::version::dependency_name(d);
        match all.iter().find(|x| x.name == n) {
            None => out.missing.push(d.clone()),
            Some(x) if !x.enabled => out.disabled.push(x.name.clone()),
            _ => {}
        }
    }
    out
}

/// Installed version older than the online latest?
pub fn is_outdated(m: &InstalledMod, list: &PackageList) -> Option<Arc<Package>> {
    let p = list.get(&m.name)?;
    (m.version < Version::parse(&p.latest().version_number)).then(|| p.clone())
}

/// "Concerning" = installed from Thunderstore but package/version no longer online (and not trusted).
pub fn is_unlinked(m: &InstalledMod, list: &PackageList) -> bool {
    if !m.online_source || list.is_empty() {
        return false;
    }
    match list.get(&m.name) {
        None => true,
        Some(p) => p.version(&m.version.to_string()).is_none(),
    }
}

#[cfg(test)]
#[path = "tests/deps.rs"]
mod tests;
