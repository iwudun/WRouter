use super::*;

/// 导出保存对话框键。
const EXPORT_DIALOG_KEY: &str = "export-data";
/// 正文 / 流事件「另存」对话框键。
const SAVE_DIALOG_KEY: &str = "wrouter-save-file";

/// 导出保存对话框的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportDialogResult {
    Chosen(Option<PathBuf>),
    Canceled,
    Unavailable,
}

impl DesktopApp {
    /// 处理每帧的导出对话框流程（`ui.show_file_dialog` + `file_dialog_outcome`）。
    pub(super) fn poll_export_dialog(&mut self, ui: &mut Ui<'_>) {
        if !self.native_file_dialog {
            return;
        }
        if self.state.export == ExportState::Choosing
            && !self.export_dialog_opened
            && self.export_payload.is_some()
        {
            ui.show_file_dialog(
                EXPORT_DIALOG_KEY,
                FileDialog::save_file()
                    .file_name(export::EXPORT_FILE_NAME)
                    .filter("JSON", &["json"]),
            );
            self.export_dialog_opened = true;
        }
        if !self.export_dialog_opened {
            return;
        }
        let outcome = ui
            .file_dialog_outcome(EXPORT_DIALOG_KEY)
            .map(|outcome| match outcome {
                FileDialogOutcome::Chosen(paths) => {
                    Some(ExportDialogResult::Chosen(paths.first().cloned()))
                }
                FileDialogOutcome::Cancelled => Some(ExportDialogResult::Canceled),
                FileDialogOutcome::Unavailable => Some(ExportDialogResult::Unavailable),
                _ => None,
            });
        let Some(Some(result)) = outcome else {
            return;
        };
        self.export_dialog_opened = false;
        self.apply_export_dialog_result(result);
    }

    /// 落地一次保存对话框结果（选定路径 / 取消 / 不可用）。
    pub(super) fn apply_export_dialog_result(&mut self, result: ExportDialogResult) {
        let payload = self.export_payload.take().unwrap_or_default();
        match result {
            ExportDialogResult::Chosen(Some(path)) => match export::write_export(&path, &payload) {
                Ok(()) => {
                    self.state.export = ExportState::Written(path.display().to_string());
                }
                Err(error) => {
                    let prefix = t(self.state.lang, TextKey::ExportFailed);
                    self.state.export = ExportState::Failed(format!("{prefix}: {error}"));
                }
            },
            ExportDialogResult::Chosen(None) | ExportDialogResult::Canceled => {
                self.state.export = ExportState::Canceled;
            }
            ExportDialogResult::Unavailable => {
                self.state.export = ExportState::Failed(
                    t(self.state.lang, TextKey::FileDialogUnavailable).to_owned(),
                );
            }
        }
    }

    /// 测试用：注入导出保存对话框结果（取消 / 选定路径）。
    pub fn complete_export(&mut self, result: ExportDialogResult) {
        if self.state.export != ExportState::Choosing {
            return;
        }
        self.apply_export_dialog_result(result);
    }

    /// 处理另存文件对话框流程（`ui.show_file_dialog` + `file_dialog_outcome`）。
    pub(super) fn poll_save_dialog(&mut self, ui: &mut Ui<'_>) {
        if !self.native_file_dialog {
            return;
        }
        if self.pending_save.is_some() && !self.save_dialog_opened {
            let name = self
                .pending_save
                .as_ref()
                .map(|(name, _)| name.clone())
                .unwrap_or_default();
            ui.show_file_dialog(SAVE_DIALOG_KEY, FileDialog::save_file().file_name(name));
            self.save_dialog_opened = true;
        }
        if !self.save_dialog_opened {
            return;
        }
        let outcome = ui
            .file_dialog_outcome(SAVE_DIALOG_KEY)
            .map(|outcome| match outcome {
                FileDialogOutcome::Chosen(paths) => {
                    Some(ExportDialogResult::Chosen(paths.first().cloned()))
                }
                FileDialogOutcome::Cancelled => Some(ExportDialogResult::Canceled),
                FileDialogOutcome::Unavailable => Some(ExportDialogResult::Unavailable),
                _ => None,
            });
        let Some(Some(result)) = outcome else {
            return;
        };
        self.save_dialog_opened = false;
        self.apply_save_dialog_result(result);
    }

    pub(super) fn apply_save_dialog_result(&mut self, result: ExportDialogResult) {
        let Some((_name, content)) = self.pending_save.take() else {
            return;
        };
        self.save_dialog_opened = false;
        if let ExportDialogResult::Chosen(Some(path)) = result
            && let Err(error) = export::write_export(&path, &content)
        {
            log::recoverable(&format!("另存文件失败: {error}"));
        }
    }

    /// 测试用：注入另存文件对话框结果（取消 / 选定路径）。
    pub fn complete_save_dialog(&mut self, result: ExportDialogResult) {
        self.apply_save_dialog_result(result);
    }
}
