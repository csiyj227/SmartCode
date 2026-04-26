//! 模糊搜索/补全组件

/// 补全候选项
#[derive(Debug, Clone)]
pub struct Candidate {
    pub text: String,
    pub description: Option<String>,
    pub score: f64,
}

/// 模糊搜索引擎
pub struct TypeaheadEngine {
    candidates: Vec<Candidate>,
}

impl TypeaheadEngine {
    pub fn new() -> Self { Self { candidates: Vec::new() } }

    /// 设置候选项列表
    pub fn set_candidates(&mut self, candidates: Vec<Candidate>) {
        self.candidates = candidates;
    }

    /// 模糊搜索
    pub fn search(&self, query: &str, max_results: usize) -> Vec<&Candidate> {
        if query.is_empty() {
            return self.candidates.iter().take(max_results).collect();
        }

        let query_lower = query.to_lowercase();
        let mut scored: Vec<_> = self.candidates.iter()
            .filter_map(|c| {
                let score = Self::fuzzy_score(&query_lower, &c.text.to_lowercase());
                if score > 0.0 { Some((c, score)) } else { None }
            })
            .collect();

        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        scored.into_iter().take(max_results).map(|(c, _)| c).collect()
    }

    /// 模糊匹配评分
    fn fuzzy_score(query: &str, target: &str) -> f64 {
        if target.starts_with(query) {
            return 100.0; // 前缀匹配最高分
        }
        if target.contains(query) {
            return 50.0; // 包含匹配
        }

        // 字符顺序匹配
        let mut target_chars = target.chars();
        let mut matched = 0;
        let query_len = query.chars().count();

        for qc in query.chars() {
            while let Some(tc) = target_chars.next() {
                if qc == tc {
                    matched += 1;
                    break;
                }
            }
        }

        if matched == query_len {
            (matched as f64 / target.chars().count() as f64) * 30.0
        } else {
            0.0
        }
    }

    /// 候选数量
    pub fn candidate_count(&self) -> usize { self.candidates.len() }
}

/// 补全状态
pub struct TypeaheadState {
    pub engine: TypeaheadEngine,
    pub query: String,
    pub results: Vec<Candidate>,
    pub selected: usize,
    pub visible: bool,
}

impl TypeaheadState {
    pub fn new() -> Self {
        Self {
            engine: TypeaheadEngine::new(),
            query: String::new(),
            results: Vec::new(),
            selected: 0,
            visible: false,
        }
    }

    /// 更新搜索查询
    pub fn update_query(&mut self, query: &str) {
        self.query = query.to_string();
        let refs = self.engine.search(query, 10);
        self.results = refs.into_iter().cloned().collect();
        self.selected = 0;
        self.visible = !self.results.is_empty();
    }

    /// 选择下一个
    pub fn select_next(&mut self) {
        if self.selected < self.results.len().saturating_sub(1) { self.selected += 1; }
    }

    /// 选择上一个
    pub fn select_prev(&mut self) {
        if self.selected > 0 { self.selected -= 1; }
    }

    /// 获取当前选中文本
    pub fn selected_text(&self) -> Option<&str> {
        self.results.get(self.selected).map(|c| c.text.as_str())
    }

    /// 关闭补全列表
    pub fn dismiss(&mut self) {
        self.visible = false;
        self.results.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_candidates() -> Vec<Candidate> {
        vec![
            Candidate { text: "/help".into(), description: Some("帮助".into()), score: 0.0 },
            Candidate { text: "/clear".into(), description: Some("清除".into()), score: 0.0 },
            Candidate { text: "/compact".into(), description: Some("压缩".into()), score: 0.0 },
            Candidate { text: "/cost".into(), description: Some("费用".into()), score: 0.0 },
            Candidate { text: "/config".into(), description: Some("配置".into()), score: 0.0 },
        ]
    }

    #[test]
    fn test_empty_query_returns_all() {
        let mut engine = TypeaheadEngine::new();
        engine.set_candidates(test_candidates());
        let results = engine.search("", 10);
        assert_eq!(results.len(), 5);
    }

    #[test]
    fn test_prefix_match() {
        let mut engine = TypeaheadEngine::new();
        engine.set_candidates(test_candidates());
        let results = engine.search("/co", 10);
        assert!(results.len() >= 2); // /compact, /cost, /config
    }

    #[test]
    fn test_exact_match() {
        let mut engine = TypeaheadEngine::new();
        engine.set_candidates(test_candidates());
        let results = engine.search("/help", 10);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].text, "/help");
    }

    #[test]
    fn test_no_match() {
        let mut engine = TypeaheadEngine::new();
        engine.set_candidates(test_candidates());
        let results = engine.search("zzz", 10);
        assert!(results.is_empty());
    }

    #[test]
    fn test_typeahead_state() {
        let mut state = TypeaheadState::new();
        state.engine.set_candidates(test_candidates());
        state.update_query("/c");
        assert!(state.visible);
        assert!(!state.results.is_empty());
    }

    #[test]
    fn test_typeahead_navigation() {
        let mut state = TypeaheadState::new();
        state.engine.set_candidates(test_candidates());
        state.update_query("/c");
        let first = state.selected_text().map(|s| s.to_string());
        state.select_next();
        let second = state.selected_text().map(|s| s.to_string());
        assert_ne!(first, second);
    }

    #[test]
    fn test_dismiss() {
        let mut state = TypeaheadState::new();
        state.engine.set_candidates(test_candidates());
        state.update_query("/c");
        state.dismiss();
        assert!(!state.visible);
    }
}
