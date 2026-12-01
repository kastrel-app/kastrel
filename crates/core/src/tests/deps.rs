use super::*;
use crate::tests::{installed, package};
use crate::thunderstore::PackageList;

fn list() -> PackageList {
    PackageList::new(
        vec![
            package("A-Pack", &[("2.0.0", &["B-Lib-1.0.0", "C-Core-1.0.0"]), ("1.0.0", &[])], &["Modpacks"]),
            package("B-Lib", &[("1.5.0", &["C-Core-2.0.0"]), ("1.0.0", &["C-Core-1.0.0"])], &[]),
            package("C-Core", &[("2.0.0", &[]), ("1.0.0", &[])], &[]),
            package("D-Mod", &[("1.0.0", &["B-Lib-1.0.0", "Gone-Pkg-1.0.0"])], &[]),
            package("E-Cycle", &[("1.0.0", &["F-Cycle-1.0.0"])], &[]),
            package("F-Cycle", &[("1.0.0", &["E-Cycle-1.0.0"])], &[]),
        ],
        None,
        None,
    )
}

fn names(c: &[Combo]) -> Vec<String> {
    c.iter().map(|c| c.dependency_string()).collect()
}

#[test]
fn lookup_finds_known_versions() {
    let l = list();
    let deps = vec!["B-Lib-1.0.0".to_string(), "B-Lib-9.9.9".into(), "Nope-X-1.0.0".into(), "bad".into()];
    let (found, unknown) = lookup(&l, &deps, false);
    assert_eq!(names(&found), vec!["B-Lib-1.0.0"]);
    assert_eq!(unknown, vec!["B-Lib-9.9.9", "Nope-X-1.0.0", "bad"]);
    let (found, unknown) = lookup(&l, &deps, true);
    assert_eq!(names(&found), vec!["B-Lib-1.5.0", "B-Lib-1.5.0"]);
    assert_eq!(unknown.len(), 2);
    assert_eq!(Combo::latest(l.get("C-Core").unwrap()).dependency_string(), "C-Core-2.0.0");
}

#[test]
fn full_list_specific_and_update_all() {
    let l = list();
    let d = Combo::latest(l.get("D-Mod").unwrap());
    // a plain mod: dependencies at their latest, already installed ones left alone
    let out = full_dependency_list(&l, &[d.clone()], &[], InstallMode::Specific);
    assert_eq!(names(&out), vec!["C-Core-2.0.0", "B-Lib-1.5.0", "D-Mod-1.0.0"]);
    let out = full_dependency_list(&l, &[d.clone()], &[installed("C-Core", "1.0.0", &[])], InstallMode::Specific);
    assert_eq!(names(&out), vec!["B-Lib-1.5.0", "D-Mod-1.0.0"]);
    let out = full_dependency_list(&l, &[d], &[installed("C-Core", "1.0.0", &[])], InstallMode::UpdateAll);
    assert_eq!(names(&out), vec!["C-Core-2.0.0", "B-Lib-1.5.0", "D-Mod-1.0.0"]);
    // a modpack: exact versions
    let a = Combo::latest(l.get("A-Pack").unwrap());
    let out = full_dependency_list(&l, &[a.clone()], &[installed("C-Core", "2.0.0", &[])], InstallMode::Specific);
    assert_eq!(names(&out), vec!["C-Core-1.0.0", "B-Lib-1.0.0", "A-Pack-2.0.0"]);
    // a dependency that is also asked for directly is listed once
    let b = Combo::latest(l.get("B-Lib").unwrap());
    let out = full_dependency_list(&l, &[b, a], &[], InstallMode::UpdateAll);
    assert_eq!(names(&out), vec!["C-Core-2.0.0", "B-Lib-1.5.0", "A-Pack-2.0.0"]);
    // cycles end
    let e = Combo::latest(l.get("E-Cycle").unwrap());
    let out = full_dependency_list(&l, &[e], &[], InstallMode::UpdateAll);
    assert_eq!(out.len(), 2);
}

#[test]
fn installed_relations() {
    let core = installed("C-Core", "1.0.0", &[]);
    let lib = installed("B-Lib", "1.0.0", &["C-Core-1.0.0"]);
    let mut top = installed("D-Mod", "1.0.0", &["B-Lib-1.0.0", "X-Missing-1.0.0"]);
    let other = installed("Z-Other", "1.0.0", &[]);
    let all = vec![core.clone(), lib.clone(), top.clone(), other.clone()];
    let n = |v: Vec<&crate::manifest::InstalledMod>| v.into_iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    assert_eq!(n(dependants(&core, &all)), vec!["B-Lib", "D-Mod"]);
    assert!(dependants(&top, &all).is_empty());
    assert_eq!(n(dependencies(&top, &all)), vec!["B-Lib", "C-Core"]);
    assert!(dependencies(&core, &all).is_empty());
    let mut disabled_lib = lib.clone();
    disabled_lib.enabled = false;
    let all2 = vec![core.clone(), disabled_lib, top.clone()];
    let i = issues(&top, &all2);
    assert_eq!(i.missing, vec!["X-Missing-1.0.0"]);
    assert_eq!(i.disabled, vec!["B-Lib"]);
    assert!(issues(&core, &all2).missing.is_empty());
    top.online_source = true;
    let _ = other;
}

#[test]
fn outdated_and_unlinked() {
    let l = list();
    let mut c = installed("C-Core", "1.0.0", &[]);
    assert_eq!(is_outdated(&c, &l).unwrap().full_name, "C-Core");
    c.version = crate::version::Version::new(2, 0, 0);
    assert!(is_outdated(&c, &l).is_none());
    assert!(is_outdated(&installed("Nope-X", "1.0.0", &[]), &l).is_none());
    // only online-installed mods can be unlinked, and only with a list loaded
    assert!(!is_unlinked(&c, &l));
    c.online_source = true;
    assert!(!is_unlinked(&c, &l));
    assert!(!is_unlinked(&c, &PackageList::default()));
    c.version = crate::version::Version::new(3, 0, 0);
    assert!(is_unlinked(&c, &l));
    let mut gone = installed("Gone-Pkg", "1.0.0", &[]);
    gone.online_source = true;
    assert!(is_unlinked(&gone, &l));
}
