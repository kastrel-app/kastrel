//! Self-update: daily check on start, hint in the status bar, install in the background,
//! restart on request. Nothing is installed without the user asking for it.
use crate::i18n::tr;
use crate::state::*;
use crate::workspace::Workspace;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::Sizable;
use gpui_kit::*;
use kastrel_core::update::{self, Release};
use kastrel_core::version::Version;
use kastrel_core::Error;

const CHECK_INTERVAL_SECS: i64 = 24 * 60 * 60;

impl Workspace {
    /// Automatic check on start, at most once a day and only for release builds.
    pub fn check_updates_if_due(&mut self) {
        if self.update_repo.is_none() || !self.settings.check_updates {
            return;
        }
        if chrono::Utc::now().timestamp() - self.settings.last_update_check < CHECK_INTERVAL_SECS {
            return;
        }
        self.check_for_update(false);
    }

    pub fn check_for_update(&mut self, manual: bool) {
        let Some(repo) = self.update_repo else { return };
        if matches!(self.update, UpdateState::Checking | UpdateState::Downloading { .. } | UpdateState::Ready(_)) {
            return;
        }
        self.update = UpdateState::Checking;
        let tx = self.tx.clone();
        let current = Version::parse(kastrel_core::APP_VERSION);
        std::thread::spawn(move || {
            let result = update::check(repo, current);
            let _ = tx.send(Msg::UpdateChecked { manual, result });
        });
    }

    pub fn on_update_checked(&mut self, manual: bool, result: Result<Option<Release>, Error>) {
        self.settings.last_update_check = chrono::Utc::now().timestamp();
        self.save_settings();
        self.update = UpdateState::Idle;
        match result {
            Ok(Some(r)) if manual || self.settings.skipped_update != r.tag => {
                self.toast(format!("{} {}", tr("Update available:"), r.tag));
                self.update = UpdateState::Available(r);
            }
            Ok(_) if manual => self.toast(tr("Kastrel is up to date")),
            Ok(_) => {}
            Err(e) if manual => self.error(e),
            Err(e) => log::warn!("update check failed: {}", e.message),
        }
    }

    pub fn install_update(&mut self) {
        let UpdateState::Available(release) = self.update.clone() else { return };
        self.update = UpdateState::Downloading { release: release.clone(), done: 0, total: 0 };
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let progress_tx = tx.clone();
            let mut last_pct = u64::MAX;
            let result = update::install(&release, move |done, total| {
                // one message per percent is plenty
                let pct = if total == 0 { done >> 20 } else { done * 100 / total };
                if pct != last_pct {
                    last_pct = pct;
                    let _ = progress_tx.send(Msg::UpdateProgress { done, total });
                }
            });
            let _ = tx.send(Msg::UpdateInstalled(result));
        });
    }

    pub fn on_update_progress(&mut self, done_now: u64, total_now: u64) {
        if let UpdateState::Downloading { done, total, .. } = &mut self.update {
            *done = done_now;
            *total = total_now;
        }
    }

    pub fn on_update_installed(&mut self, result: Result<(), Error>) {
        let UpdateState::Downloading { release, .. } = std::mem::take(&mut self.update) else { return };
        match result {
            Ok(()) => {
                self.toast(tr("Update installed. Restart Kastrel to use it."));
                self.update = UpdateState::Ready(release);
            }
            Err(e) => {
                self.update = UpdateState::Available(release);
                self.error(e);
            }
        }
    }

    pub fn skip_update(&mut self) {
        if let UpdateState::Available(r) = &self.update {
            self.settings.skipped_update = r.tag.clone();
            self.save_settings();
            self.update = UpdateState::Idle;
        }
    }

    pub fn restart_for_update(&mut self, cx: &mut Context<Self>) {
        self.save_settings();
        match update::restart() {
            Ok(()) => cx.quit(),
            Err(e) => self.error(e),
        }
    }

    /// Status bar element for the current update state.
    pub fn render_update_hint(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.pal;
        match &self.update {
            UpdateState::Available(r) => Some(
                Button::new("update-hint")
                    .xsmall()
                    .primary()
                    .icon(IconName::CloudDownload)
                    .label(format!("Update {}", r.tag))
                    .on_click(cx.listener(|_, _, window, cx| crate::dialogs::update(cx.entity(), window, cx)))
                    .into_any_element(),
            ),
            UpdateState::Downloading { done, total, .. } => {
                let pct = if *total == 0 { 0 } else { done * 100 / total };
                Some(div().text_color(p.accent).child(format!("{} {pct}%", tr("Downloading update"))).into_any_element())
            }
            UpdateState::Ready(r) => Some(
                Button::new("update-restart")
                    .xsmall()
                    .primary()
                    .icon(IconName::RotateCw)
                    .label(tr("Restart to update"))
                    .tooltip(format!("Kastrel {}", r.tag))
                    .on_click(cx.listener(|this, _, _, cx| this.restart_for_update(cx)))
                    .into_any_element(),
            ),
            UpdateState::Idle | UpdateState::Checking => None,
        }
    }
}
