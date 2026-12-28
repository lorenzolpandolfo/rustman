use std::path::PathBuf;

use gpui::Context;

use crate::services::updater::{ReleaseInfo, UpdaterService};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading(ReleaseInfo),
    Downloaded {
        release: ReleaseInfo,
        path: PathBuf,
    },
    Error {
        release: Option<ReleaseInfo>,
        message: String,
    },
}

pub struct UpdaterState {
    status: UpdateStatus,
    dismissed: bool,
}

impl Default for UpdaterState {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdaterState {
    pub fn new() -> Self {
        Self {
            status: UpdateStatus::Idle,
            dismissed: false,
        }
    }

    pub fn status(&self) -> &UpdateStatus {
        &self.status
    }

    pub fn is_dismissed(&self) -> bool {
        self.dismissed
    }

    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.dismissed = true;
        cx.notify();
    }

    pub fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        self.status = UpdateStatus::Checking;
        let service = cx.global::<UpdaterService>().clone();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { service.fetch_latest_release() })
                .await;

            this.update(cx, |state, cx| {
                state.status = match result {
                    Ok(Some(release)) => {
                        state.dismissed = false;
                        UpdateStatus::Available(release)
                    }
                    Ok(None) | Err(_) => UpdateStatus::UpToDate,
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn download_update(&mut self, cx: &mut Context<Self>) {
        let release = match &self.status {
            UpdateStatus::Available(info) => info.clone(),
            UpdateStatus::Error {
                release: Some(info),
                ..
            } => info.clone(),
            _ => return,
        };
        let service = cx.global::<UpdaterService>().clone();
        let dest_dir = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let asset = release.asset.clone();
        self.status = UpdateStatus::Downloading(release.clone());
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { service.download_asset(&asset, &dest_dir) })
                .await;

            this.update(cx, |state, cx| {
                state.status = match result {
                    Ok(path) => UpdateStatus::Downloaded { release, path },
                    Err(message) => UpdateStatus::Error {
                        release: Some(release),
                        message,
                    },
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::services::updater::{ReleaseAsset, UpdateBackend};

    struct FakeUpdateBackend {
        release: Option<ReleaseInfo>,
        saved_path: PathBuf,
    }

    impl UpdateBackend for FakeUpdateBackend {
        fn fetch_latest_release(&self) -> Result<Option<ReleaseInfo>, String> {
            Ok(self.release.clone())
        }

        fn download_asset(&self, _asset: &ReleaseAsset, _dest_dir: &Path) -> Result<PathBuf, String> {
            Ok(self.saved_path.clone())
        }
    }

    #[gpui::test]
    async fn detects_and_downloads_available_update(cx: &mut TestAppContext) {
        let info = ReleaseInfo {
            version: "1.2.0".to_string(),
            tag_name: "v1.2.0".to_string(),
            html_url: "https://example.com/release".to_string(),
            asset: ReleaseAsset {
                name: "rustman-linux-x86_64-v1.2.0.tar.gz".to_string(),
                download_url: "https://example.com/asset".to_string(),
            },
        };
        let saved = PathBuf::from("/tmp/rustman-linux-x86_64-v1.2.0.tar.gz");
        cx.set_global(UpdaterService::new(Arc::new(FakeUpdateBackend {
            release: Some(info.clone()),
            saved_path: saved.clone(),
        })));

        let state = cx.new(|_| UpdaterState::new());
        state.update(cx, |s, cx| s.check_for_updates(cx));
        cx.run_until_parked();
        state.read_with(cx, |s, _| {
            assert_eq!(s.status(), &UpdateStatus::Available(info.clone()));
        });

        state.update(cx, |s, cx| s.download_update(cx));
        cx.run_until_parked();
        state.read_with(cx, |s, _| {
            assert_eq!(
                s.status(),
                &UpdateStatus::Downloaded {
                    release: info,
                    path: saved,
                }
            );
        });
    }
}
