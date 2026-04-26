//! Detailed cost reporting service
//!
//! Generates per-model and per-tool cost breakdowns, with daily and
//! weekly summaries. Supports table and JSON output formats.

use std::collections::HashMap;

/// A single cost entry recorded from an API call.
#[derive(Debug, Clone)]
pub struct CostEntry {
    pub model: String,
    pub tool_name: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
    /// Day key in YYYY-MM-DD format.
    pub day: String,
}

/// Aggregated cost for a grouping key.
#[derive(Debug, Clone, Default)]
pub struct CostAggregate {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_cost_usd: f64,
    pub request_count: u64,
}

impl CostAggregate {
    fn record(&mut self, entry: &CostEntry) {
        self.input_tokens += entry.input_tokens;
        self.output_tokens += entry.output_tokens;
        self.total_cost_usd += entry.cost_usd;
        self.request_count += 1;
    }

    /// Average cost per request.
    pub fn avg_cost_per_request(&self) -> f64 {
        if self.request_count == 0 {
            return 0.0;
        }
        self.total_cost_usd / self.request_count as f64
    }
}

/// Full cost report with breakdowns.
#[derive(Debug, Clone)]
pub struct CostReportData {
    pub total: CostAggregate,
    pub by_model: HashMap<String, CostAggregate>,
    pub by_tool: HashMap<String, CostAggregate>,
    pub by_day: HashMap<String, CostAggregate>,
}

/// Cost reporting engine.
#[derive(Debug)]
pub struct CostReport {
    entries: Vec<CostEntry>,
}

impl CostReport {
    /// Create a new empty cost report.
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Record a cost entry.
    pub fn record(&mut self, entry: CostEntry) {
        self.entries.push(entry);
    }

    /// Number of recorded entries.
    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    /// Generate a full report from all recorded entries.
    pub fn generate_report(&self) -> CostReportData {
        let mut total = CostAggregate::default();
        let mut by_model: HashMap<String, CostAggregate> = HashMap::new();
        let mut by_tool: HashMap<String, CostAggregate> = HashMap::new();
        let mut by_day: HashMap<String, CostAggregate> = HashMap::new();

        for entry in &self.entries {
            total.record(entry);
            by_model
                .entry(entry.model.clone())
                .or_default()
                .record(entry);
            if let Some(ref tool) = entry.tool_name {
                by_tool.entry(tool.clone()).or_default().record(entry);
            }
            by_day
                .entry(entry.day.clone())
                .or_default()
                .record(entry);
        }

        CostReportData {
            total,
            by_model,
            by_tool,
            by_day,
        }
    }

    /// Generate a report filtered to entries matching a specific day prefix.
    /// For weekly summaries, pass a prefix like "2024-01" to match all days
    /// in that month, or use `daily_summary` / `weekly_summary` helpers.
    pub fn filter_by_day_prefix(&self, prefix: &str) -> Vec<&CostEntry> {
        self.entries
            .iter()
            .filter(|e| e.day.starts_with(prefix))
            .collect()
    }

    /// Get a daily summary: map of day -> CostAggregate.
    pub fn daily_summary(&self) -> HashMap<String, CostAggregate> {
        self.generate_report().by_day
    }

    /// Get a weekly summary: entries grouped by ISO week string "YYYY-WNN".
    pub fn weekly_summary(&self) -> HashMap<String, CostAggregate> {
        let mut by_week: HashMap<String, CostAggregate> = HashMap::new();
        for entry in &self.entries {
            let week_key = day_to_week_key(&entry.day);
            by_week.entry(week_key).or_default().record(entry);
        }
        by_week
    }

    /// Format the report as an ASCII table.
    pub fn format_as_table(&self) -> String {
        let report = self.generate_report();
        let mut lines = Vec::new();

        lines.push("=== Cost Report ===".to_string());
        lines.push(format!(
            "Total: ${:.4} ({} requests, {} input tokens, {} output tokens)",
            report.total.total_cost_usd,
            report.total.request_count,
            report.total.input_tokens,
            report.total.output_tokens,
        ));
        lines.push(String::new());

        // Per-model breakdown
        lines.push("--- By Model ---".to_string());
        let mut models: Vec<_> = report.by_model.iter().collect();
        models.sort_by(|a, b| b.1.total_cost_usd.partial_cmp(&a.1.total_cost_usd).unwrap());
        for (model, agg) in &models {
            lines.push(format!(
                "  {:<30} ${:.4}  ({} reqs)",
                model, agg.total_cost_usd, agg.request_count,
            ));
        }

        // Per-tool breakdown
        if !report.by_tool.is_empty() {
            lines.push(String::new());
            lines.push("--- By Tool ---".to_string());
            let mut tools: Vec<_> = report.by_tool.iter().collect();
            tools.sort_by(|a, b| b.1.total_cost_usd.partial_cmp(&a.1.total_cost_usd).unwrap());
            for (tool, agg) in &tools {
                lines.push(format!(
                    "  {:<30} ${:.4}  ({} reqs)",
                    tool, agg.total_cost_usd, agg.request_count,
                ));
            }
        }

        // Per-day breakdown
        if !report.by_day.is_empty() {
            lines.push(String::new());
            lines.push("--- By Day ---".to_string());
            let mut days: Vec<_> = report.by_day.iter().collect();
            days.sort_by_key(|(day, _)| day.to_string());
            for (day, agg) in &days {
                lines.push(format!(
                    "  {:<30} ${:.4}  ({} reqs)",
                    day, agg.total_cost_usd, agg.request_count,
                ));
            }
        }

        lines.join("\n")
    }

    /// Format the report as JSON (manually, no serde dependency on the report struct).
    pub fn format_as_json(&self) -> String {
        let report = self.generate_report();
        let mut parts = Vec::new();

        // Total
        parts.push(format!(
            r#"  "total": {{"cost_usd": {:.6}, "requests": {}, "input_tokens": {}, "output_tokens": {}}}"#,
            report.total.total_cost_usd,
            report.total.request_count,
            report.total.input_tokens,
            report.total.output_tokens,
        ));

        // By model
        let model_entries: Vec<String> = {
            let mut models: Vec<_> = report.by_model.iter().collect();
            models.sort_by_key(|(k, _)| k.to_string());
            models
                .iter()
                .map(|(k, v)| {
                    format!(
                        r#"    "{}": {{"cost_usd": {:.6}, "requests": {}}}"#,
                        k, v.total_cost_usd, v.request_count,
                    )
                })
                .collect()
        };
        parts.push(format!("  \"by_model\": {{\n{}\n  }}", model_entries.join(",\n")));

        // By tool
        let tool_entries: Vec<String> = {
            let mut tools: Vec<_> = report.by_tool.iter().collect();
            tools.sort_by_key(|(k, _)| k.to_string());
            tools
                .iter()
                .map(|(k, v)| {
                    format!(
                        r#"    "{}": {{"cost_usd": {:.6}, "requests": {}}}"#,
                        k, v.total_cost_usd, v.request_count,
                    )
                })
                .collect()
        };
        parts.push(format!("  \"by_tool\": {{\n{}\n  }}", tool_entries.join(",\n")));

        format!("{{\n{}\n}}", parts.join(",\n"))
    }

    /// Clear all recorded entries.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

impl Default for CostReport {
    fn default() -> Self {
        Self::new()
    }
}

/// Convert a "YYYY-MM-DD" day to a simple week key "YYYY-WNN".
/// Uses a simplistic approach: week = day_of_year / 7.
fn day_to_week_key(day: &str) -> String {
    let parts: Vec<&str> = day.split('-').collect();
    if parts.len() != 3 {
        return "unknown".to_string();
    }
    let year: u32 = parts[0].parse().unwrap_or(0);
    let month: u32 = parts[1].parse().unwrap_or(1);
    let day_num: u32 = parts[2].parse().unwrap_or(1);

    // Approximate day of year
    let days_before_month = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let idx = (month as usize).saturating_sub(1).min(11);
    let day_of_year = days_before_month[idx] + day_num;
    let week = day_of_year / 7;

    format!("{}-W{:02}", year, week)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entries() -> Vec<CostEntry> {
        vec![
            CostEntry {
                model: "smartcode-3".to_string(),
                tool_name: Some("Read".to_string()),
                input_tokens: 1000,
                output_tokens: 500,
                cost_usd: 0.01,
                day: "2024-03-01".to_string(),
            },
            CostEntry {
                model: "smartcode-3".to_string(),
                tool_name: Some("Edit".to_string()),
                input_tokens: 2000,
                output_tokens: 1000,
                cost_usd: 0.02,
                day: "2024-03-01".to_string(),
            },
            CostEntry {
                model: "gpt-4".to_string(),
                tool_name: None,
                input_tokens: 500,
                output_tokens: 200,
                cost_usd: 0.005,
                day: "2024-03-02".to_string(),
            },
            CostEntry {
                model: "smartcode-3".to_string(),
                tool_name: Some("Read".to_string()),
                input_tokens: 800,
                output_tokens: 400,
                cost_usd: 0.008,
                day: "2024-03-08".to_string(),
            },
        ]
    }

    fn build_report() -> CostReport {
        let mut cr = CostReport::new();
        for e in sample_entries() {
            cr.record(e);
        }
        cr
    }

    #[test]
    fn test_generate_report_totals() {
        let cr = build_report();
        let report = cr.generate_report();
        assert_eq!(report.total.request_count, 4);
        assert_eq!(report.total.input_tokens, 4300);
        assert_eq!(report.total.output_tokens, 2100);
        assert!((report.total.total_cost_usd - 0.043).abs() < 0.0001);
    }

    #[test]
    fn test_generate_report_by_model() {
        let cr = build_report();
        let report = cr.generate_report();
        assert_eq!(report.by_model.len(), 2);
        let smartcode = report.by_model.get("smartcode-3").unwrap();
        assert_eq!(smartcode.request_count, 3);
        let gpt = report.by_model.get("gpt-4").unwrap();
        assert_eq!(gpt.request_count, 1);
    }

    #[test]
    fn test_generate_report_by_tool() {
        let cr = build_report();
        let report = cr.generate_report();
        assert_eq!(report.by_tool.len(), 2); // Read and Edit
        let read = report.by_tool.get("Read").unwrap();
        assert_eq!(read.request_count, 2);
    }

    #[test]
    fn test_daily_summary() {
        let cr = build_report();
        let daily = cr.daily_summary();
        assert_eq!(daily.len(), 3);
        let day1 = daily.get("2024-03-01").unwrap();
        assert_eq!(day1.request_count, 2);
    }

    #[test]
    fn test_weekly_summary() {
        let cr = build_report();
        let weekly = cr.weekly_summary();
        // 2024-03-01 and 2024-03-02 should be in the same week
        // 2024-03-08 in a different week
        assert!(weekly.len() >= 2);
    }

    #[test]
    fn test_format_as_table() {
        let cr = build_report();
        let table = cr.format_as_table();
        assert!(table.contains("Cost Report"));
        assert!(table.contains("smartcode-3"));
        assert!(table.contains("gpt-4"));
        assert!(table.contains("By Model"));
        assert!(table.contains("By Tool"));
    }

    #[test]
    fn test_format_as_json() {
        let cr = build_report();
        let json = cr.format_as_json();
        assert!(json.contains("\"total\""));
        assert!(json.contains("\"by_model\""));
        assert!(json.contains("\"by_tool\""));
        assert!(json.contains("smartcode-3"));
    }

    #[test]
    fn test_avg_cost_per_request() {
        let cr = build_report();
        let report = cr.generate_report();
        let avg = report.total.avg_cost_per_request();
        assert!((avg - 0.043 / 4.0).abs() < 0.0001);
    }

    #[test]
    fn test_empty_report() {
        let cr = CostReport::new();
        let report = cr.generate_report();
        assert_eq!(report.total.request_count, 0);
        assert_eq!(report.total.total_cost_usd, 0.0);
        assert!(report.by_model.is_empty());
    }

    #[test]
    fn test_clear() {
        let mut cr = build_report();
        assert_eq!(cr.entry_count(), 4);
        cr.clear();
        assert_eq!(cr.entry_count(), 0);
    }

    #[test]
    fn test_filter_by_day_prefix() {
        let cr = build_report();
        let march_first = cr.filter_by_day_prefix("2024-03-01");
        assert_eq!(march_first.len(), 2);
        let march = cr.filter_by_day_prefix("2024-03");
        assert_eq!(march.len(), 4);
    }

    #[test]
    fn test_day_to_week_key() {
        let key = day_to_week_key("2024-03-01");
        assert!(key.starts_with("2024-W"));
    }
}
