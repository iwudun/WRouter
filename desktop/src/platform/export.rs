//! 导出数据落盘（窗口内的文件对话框流程在 `app.rs` 用 `ui.show_file_dialog`）。
//!
//! 导出内容来自后端 RPC `exportData`；界面拿到路径后调用 [`write_export`] 写入，
//! 失败如实返回原因（不静默）。

use std::path::Path;

/// 保存对话框默认文件名。
pub const EXPORT_FILE_NAME: &str = "wrouter-export.json";

/// 把导出 JSON 文本写入用户选择的路径。
pub fn write_export(path: &Path, payload: &str) -> Result<(), String> {
    std::fs::write(path, payload).map_err(|error| format!("写入导出文件失败: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_payload_to_chosen_path() {
        let dir = std::env::temp_dir().join(format!("wrouter-export-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(EXPORT_FILE_NAME);
        write_export(&path, "{\"version\":1}").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"version\":1}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reports_write_failure_instead_of_silently_passing() {
        let missing_dir = std::env::temp_dir()
            .join(format!("wrouter-export-missing-{}", std::process::id()))
            .join("nested")
            .join("file.json");
        assert!(write_export(&missing_dir, "{}").is_err());
    }
}
