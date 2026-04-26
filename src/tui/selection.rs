//! 文本选区管理 — 复刻 SmartCode 的 selection.ts
//!
//! 跟踪鼠标拖选的锚点和焦点，支持 copy-on-select。

/// 文本选区状态
#[derive(Debug, Clone)]
pub struct TextSelection {
    /// 选择锚点（拖选起始位置）— (col, row) 屏幕坐标
    pub anchor: Option<(u16, u16)>,
    /// 选择焦点（当前拖选位置）— (col, row) 屏幕坐标
    pub focus: Option<(u16, u16)>,
    /// 是否正在拖选
    pub dragging: bool,
}

impl TextSelection {
    pub fn new() -> Self {
        Self {
            anchor: None,
            focus: None,
            dragging: false,
        }
    }

    /// 开始选择（鼠标按下）
    pub fn start(&mut self, col: u16, row: u16) {
        self.anchor = Some((col, row));
        self.focus = Some((col, row));
        self.dragging = true;
    }

    /// 扩展选择（鼠标拖动）
    pub fn extend(&mut self, col: u16, row: u16) {
        if self.dragging {
            self.focus = Some((col, row));
        }
    }

    /// 结束选择（鼠标释放），返回是否有有效选区
    pub fn finish(&mut self) -> bool {
        self.dragging = false;
        self.has_selection()
    }

    /// 清除选区
    pub fn clear(&mut self) {
        self.anchor = None;
        self.focus = None;
        self.dragging = false;
    }

    /// 是否有有效选区（锚点和焦点不同）
    pub fn has_selection(&self) -> bool {
        match (self.anchor, self.focus) {
            (Some(a), Some(f)) => a != f,
            _ => false,
        }
    }

    /// 返回排序后的选区范围 (start_row, start_col, end_row, end_col)
    ///
    /// 确保 start <= end，便于渲染和文本提取。
    pub fn sorted_range(&self) -> Option<(u16, u16, u16, u16)> {
        let (ac, ar) = self.anchor?;
        let (fc, fr) = self.focus?;
        if ar == fr && ac == fc {
            return None;
        }
        // 按 (row, col) 排序
        if ar < fr || (ar == fr && ac < fc) {
            Some((ar, ac, fr, fc))
        } else {
            Some((fr, fc, ar, ac))
        }
    }
}

impl Default for TextSelection {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_selection_empty() {
        let sel = TextSelection::new();
        assert!(!sel.has_selection());
        assert!(!sel.dragging);
        assert!(sel.sorted_range().is_none());
    }

    #[test]
    fn test_start_and_no_drag() {
        let mut sel = TextSelection::new();
        sel.start(5, 10);
        // Anchor == focus, no selection
        assert!(!sel.has_selection());
        assert!(sel.dragging);
    }

    #[test]
    fn test_drag_creates_selection() {
        let mut sel = TextSelection::new();
        sel.start(5, 10);
        sel.extend(20, 12);
        assert!(sel.has_selection());
        assert!(sel.dragging);
    }

    #[test]
    fn test_finish_returns_has_selection() {
        let mut sel = TextSelection::new();
        sel.start(5, 10);
        sel.extend(20, 12);
        assert!(sel.finish());
        assert!(!sel.dragging);
        assert!(sel.has_selection());
    }

    #[test]
    fn test_finish_no_drag_returns_false() {
        let mut sel = TextSelection::new();
        sel.start(5, 10);
        // No extend — anchor == focus
        assert!(!sel.finish());
    }

    #[test]
    fn test_clear() {
        let mut sel = TextSelection::new();
        sel.start(5, 10);
        sel.extend(20, 12);
        sel.clear();
        assert!(!sel.has_selection());
        assert!(sel.anchor.is_none());
        assert!(sel.focus.is_none());
    }

    #[test]
    fn test_sorted_range_forward() {
        let mut sel = TextSelection::new();
        sel.start(5, 10);
        sel.extend(20, 12);
        assert_eq!(sel.sorted_range(), Some((10, 5, 12, 20)));
    }

    #[test]
    fn test_sorted_range_backward() {
        let mut sel = TextSelection::new();
        sel.start(20, 12);
        sel.extend(5, 10);
        assert_eq!(sel.sorted_range(), Some((10, 5, 12, 20)));
    }

    #[test]
    fn test_sorted_range_same_row() {
        let mut sel = TextSelection::new();
        sel.start(20, 10);
        sel.extend(5, 10);
        assert_eq!(sel.sorted_range(), Some((10, 5, 10, 20)));
    }

    #[test]
    fn test_extend_without_dragging_ignored() {
        let mut sel = TextSelection::new();
        sel.start(5, 10);
        sel.finish();
        sel.extend(30, 20); // dragging is false, should be ignored
        // Focus should still be (5, 10) from start
        assert_eq!(sel.focus, Some((5, 10)));
    }
}
