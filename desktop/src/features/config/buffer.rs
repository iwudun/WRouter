//! 文本输入的本地编辑缓冲（方案 §3.2）：输入直接改本地缓冲，失焦或回车才
//! 提交进 `draft`；保存回包或外部刷新只同步「未在编辑」的缓冲，不打断输入。

/// 单字段的本地编辑缓冲。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextEditBuffer {
    /// 正在编辑的文本。
    pub text: String,
    /// 自上次提交后是否有未提交改动。
    pub dirty: bool,
}

impl TextEditBuffer {
    pub fn new(value: &str) -> Self {
        Self {
            text: value.to_owned(),
            dirty: false,
        }
    }

    /// 从权威值同步：正在编辑（有未提交改动）时不动输入框内容。
    pub fn sync(&mut self, value: &str) {
        if !self.dirty {
            self.text = value.to_owned();
        }
    }

    /// 输入框内容变化（尚未提交）。
    pub fn edit(&mut self, text: impl Into<String>) {
        let text = text.into();
        if self.text != text {
            self.text = text;
            self.dirty = true;
        }
    }

    /// 失焦或回车：交出待提交的文本并退出编辑态。无改动时返回 `None`。
    pub fn take_commit(&mut self) -> Option<String> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        Some(self.text.clone())
    }

    /// 外部强制重置（例如撤消未保存编辑）。
    pub fn reset(&mut self, value: &str) {
        self.text = value.to_owned();
        self.dirty = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_does_not_overwrite_in_progress_input() {
        let mut buffer = TextEditBuffer::new("saved");
        buffer.edit("typ");
        buffer.sync("from-server");
        assert_eq!(buffer.text, "typ", "编辑中不被回包覆盖（S2）");
        assert_eq!(buffer.take_commit().as_deref(), Some("typ"));
        assert!(buffer.take_commit().is_none(), "未改动不重复提交");
        buffer.sync("from-server");
        assert_eq!(buffer.text, "from-server");
    }

    #[test]
    fn commit_releases_edit_state_for_next_sync() {
        let mut buffer = TextEditBuffer::new("a");
        buffer.edit("abc");
        assert_eq!(buffer.take_commit().as_deref(), Some("abc"));
        buffer.sync("abc!");
        assert_eq!(buffer.text, "abc!");
    }
}
