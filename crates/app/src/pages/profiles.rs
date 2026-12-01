//! Profiles page: create, rename, duplicate, delete, import and export.
use crate::i18n::tr;
use crate::state::*;
use crate::workspace::*;
use gpui_kit::*;
use kastrel_core::{export, fsutil, profile, Error};

impl Workspace {
    pub fn export_file(&mut self, cx: &mut Context<Self>) {
        if self.mods.is_empty() {
            self.error(Error::new(tr("Profile is empty"), tr("The profile must contain at least one mod to export it as a file.")));
            cx.notify();
            return;
        }
        let exports = self.paths.exports_dir(&self.folder());
        let _ = std::fs::create_dir_all(&exports);
        let name = format!("{}_{}.r2z", self.profile, chrono::Utc::now().timestamp_millis());
        let rx = cx.prompt_for_new_path(&exports, Some(&name));
        let profile_dir = self.profile_dir();
        let pname = self.profile.clone();
        let tx = self.tx.clone();
        let share = self.ap_share_for_export();
        cx.spawn(async move |_, _| {
            if let Ok(Ok(Some(path))) = rx.await {
                std::thread::spawn(move || match export::build_r2z_with(&profile_dir, &pname, &path, share) {
                    Ok(_) => {
                        fsutil::reveal_path(&path);
                        let _ = tx.send(Msg::Toast(format!("Exported profile to {}", path.display())));
                    }
                    Err(e) => {
                        let _ = tx.send(Msg::Error(e));
                    }
                });
            }
        })
        .detach();
    }

    pub fn export_code(&mut self, cx: &mut Context<Self>) {
        if self.mods.is_empty() {
            self.error(Error::new(tr("Profile is empty"), tr("The profile must contain at least one mod to export it as a code.")));
            cx.notify();
            return;
        }
        self.set.exporting = true;
        let dest = self.paths.exports_dir(&self.folder()).join(format!("{}.r2z", self.profile));
        let profile_dir = self.profile_dir();
        let pname = self.profile.clone();
        let tx = self.tx.clone();
        let share = self.ap_share_for_export();
        std::thread::spawn(move || {
            let r = export::build_r2z_with(&profile_dir, &pname, &dest, share).and_then(|_| export::upload_code(&dest));
            let _ = tx.send(Msg::CodeExported(r));
        });
        self.toast(tr("Uploading profile…"));
        cx.notify();
    }

    pub fn pick_import_file(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(tr("Import profile").into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(p) = paths.into_iter().next() {
                    let _ = this.update(cx, |this, cx| {
                        this.load_import_file(p);
                        cx.notify()
                    });
                }
            }
        })
        .detach();
    }

    pub fn import_code(&mut self, code: String, cx: &mut Context<Self>) {
        let dir = self.paths.import_cache();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = export::download_code(&code, &dir).and_then(|p| export::read_profile_file(&p).map(|f| (p, f)));
            let _ = tx.send(Msg::ImportLoaded(r));
        });
        self.toast(tr("Downloading profile…"));
        cx.notify();
    }

    /// Install an import plan into a new or existing profile.
    pub fn run_import(&mut self, zip: std::path::PathBuf, fmt: export::ExportFormat, target: String, update_existing: bool, cx: &mut Context<Self>) {
        let Some(list) = self.packages() else { return };
        let Some(game) = self.game.clone() else { return };
        let plan = export::plan_import(fmt, &list);
        let paths = self.paths.clone();
        let eco = self.eco.clone();
        let tx = self.tx.clone();
        let ignore_cache = self.eff().ignore_cache;
        self.set.importing = Some(target.clone());
        let id = self.next_job;
        self.next_job += 1;
        self.jobs.push(Job { id, title: format!("Import profile {target}"), game: game.settings_identifier.clone(), profile: target.clone(), combos: plan.known.clone(), state: JobState::Queued });
        self.worker.run(move || {
            let folder = game.internal_folder_name.clone();
            let profiles_dir = paths.profiles_dir(&folder);
            let tmp_name = if update_existing { profile::update_tmp_name().to_string() } else { target.clone() };
            let tx2 = tx.clone();
            let r = (|| -> kastrel_core::Result<()> {
                let cancel = std::sync::atomic::AtomicBool::new(false);
                kastrel_core::download::download_all(&paths, &folder, &plan.known, ignore_cache, &cancel, &|p| {
                    let _ = tx2.send(Msg::JobState { id, state: JobState::Downloading { name: p.current.clone(), pct: p.percent(), total: p.total, extracting: p.extracting } });
                })?;
                let tmp = profiles_dir.join(&tmp_name);
                if update_existing {
                    fsutil::remove_dir_if_exists(&tmp)?;
                }
                profile::create(&profiles_dir, &tmp_name)?;
                let ctx = kastrel_core::install::Ctx::new(&paths, &eco, &game, &tmp_name);
                let disabled: Vec<String> = plan.format.mods.iter().filter(|m| !m.enabled).map(|m| m.name.clone()).collect();
                let tx3 = tx.clone();
                let res = kastrel_core::install::install_combos(&ctx, &plan.known, Some(&disabled), &move |i, n, name| {
                    let _ = tx3.send(Msg::JobState { id, state: JobState::Installing { i, n, name: name.to_string() } });
                })
                .and_then(|_| export::extract_configs(&zip, &ctx.profile));
                if let Err(e) = res {
                    let _ = fsutil::remove_dir_if_exists(&tmp);
                    return Err(e);
                }
                // an Archipelago connection that was shared with the profile
                if let Some(ap) = kastrel_core::archipelago::adopt_shared(&tmp) {
                    let _ = kastrel_core::archipelago::prepare_launch(&tmp, &game, &ap, &kastrel_core::archipelago::Recipes::current());
                }
                if update_existing {
                    let final_dir = profiles_dir.join(&target);
                    fsutil::remove_dir_if_exists(&final_dir)?;
                    std::fs::rename(&tmp, &final_dir)?;
                }
                Ok(())
            })();
            let _ = tx.send(Msg::JobState { id, state: match &r { Ok(_) => JobState::Done, Err(e) => JobState::Failed(e.clone()) } });
            let _ = tx.send(Msg::ImportDone { game: game.settings_identifier.clone(), profile: target, result: r });
        });
        self.navigate(Page::Downloads, cx);
    }

    /// Duplicate a profile (name gets a " copy" suffix).
    pub fn duplicate_profile(&mut self, src: &str, cx: &mut Context<Self>) {
        let dir = self.paths.profiles_dir(&self.folder());
        let mut i = 1;
        let new = loop {
            let cand = if i == 1 { format!("{src} copy") } else { format!("{src} copy {i}") };
            if !self.profiles.iter().any(|p| p.eq_ignore_ascii_case(&cand)) {
                break cand;
            }
            i += 1;
        };
        match profile::duplicate(&dir, src, &new) {
            Ok(()) => {
                self.record(UndoAction::ProfileCreate { game: self.sid(), name: new.clone() });
                self.refresh_profiles();
                self.select_profile(&new, cx);
                self.toast(format!("{} \"{new}\"", tr("Created")));
            }
            Err(e) => self.error(e),
        }
        cx.notify()
    }

    /// Delete (Default: clear) a profile after confirmation; undo restores it from the trash.
    pub fn confirm_delete_profile(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let ws = cx.entity();
        let is_default = name == profile::DEFAULT;
        crate::dialogs::confirm(
            window,
            cx,
            format!("{} \"{name}\"?", if is_default { tr("Clear profile") } else { tr("Delete profile") }),
            tr("This will remove all mods and config files installed in this profile. You can undo this with Ctrl+Z.").to_string(),
            if is_default { tr("Clear profile") } else { tr("Delete profile") },
            true,
            move |_, cx| {
                let n = name.clone();
                ws.update(cx, |this, cx| {
                    let dir = this.paths.profiles_dir(&this.folder());
                    match profile::delete_to_trash(&dir, &n, &this.paths.trash_dir()) {
                        Ok(t) => {
                            this.record(UndoAction::ProfileDelete { game: this.sid(), name: n.clone(), trashed: t });
                            this.refresh_profiles();
                            if this.profile == n || n == profile::DEFAULT {
                                this.select_profile(profile::DEFAULT, cx);
                            }
                            this.toast(format!("\"{n}\" {}", tr("deleted. Press Ctrl+Z to undo.")));
                        }
                        Err(e) => this.error(e),
                    }
                    cx.notify()
                })
            },
        );
    }
}

#[cfg(test)]
#[path = "../tests/profiles.rs"]
mod tests;
