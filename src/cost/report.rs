//! Cost reporting and analytics.
//!
//! Provides per-model breakdowns, per-session cost tracking, daily trends,
//! and turn-based estimations built on top of `CostTracker` data.

use super::tracker::CostTracker;
use super::format::format_cost;

/// A per-model cost breakdown entry.
#[derive(Debug, Clone)]
pub struct ModelBreakdown {
    pub model: String,
    pub cost_usd: f64,
    pub request_count: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Percentage of total cost attributed to this model.
    pub cost_percentage: f64,
}

/// A single session's cost summary.
#[derive(Debug, Clone)]
pub struct SessionCost {
    pub session_id: String,
    pub total_cost: f64,
    pub request_count: u64,
}

/// One data point in a daily spending trend.
#[derive(Debug, Clone)]
pub struct DailySpend {
    /// Day label (e.g. "2025-04-09").
    pub day: String,
    pub cost_usd: f64,
    pub request_count: u64,
}

/// Formatted cost report (plain text).
#[derive(Debug, Clone)]
pub struct CostReport {
    pub title: String,
    pub body: String,
}

/// Analytics engine that produces reports from cost data.
pub struct CostAnalytics;

impl CostAnalytics {
    /// Break down costs by model, sorted by cost descending.
    pub fn per_model_breakdown(tracker: &CostTracker) -> Vec<ModelBreakdown> {
        let total = tracker.total_cost();
        let mut items: Vec<ModelBreakdown> = tracker
            .model_costs()
            .iter()
            .map(|(model, mc)| ModelBreakdown {
                model: model.clone(),
                cost_usd: mc.cost_usd,
                request_count: mc.request_count,
                input_tokens: mc.input_tokens,
                output_tokens: mc.output_tokens,
                cost_percentage: if total > 0.0 {
                    mc.cost_usd / total * 100.0
                } else {
                    0.0
                },
            })
            .collect();
        items.sort_by(|a, b| b.cost_usd.partial_cmp(&a.cost_usd).unwrap_or(std::cmp::Ordering::Equal));
        items
    }

    /// Summarise costs across multiple sessions.
    ///
    /// `sessions` is a list of `(session_id, CostTracker)` pairs.
    pub fn per_session_costs(sessions: &[(String, CostTracker)]) -> Vec<SessionCost> {
        let mut result: Vec<SessionCost> = sessions
            .iter()
            .map(|(id, t)| SessionCost {
                session_id: id.clone(),
                total_cost: t.total_cost(),
                request_count: t.total_requests(),
            })
            .collect();
        result.sort_by(|a, b| b.total_cost.partial_cmp(&a.total_cost).unwrap_or(std::cmp::Ordering::Equal));
        result
    }

    /// Compute daily cost trend from a list of `(day_label, cost, requests)` records.
    ///
    /// The caller is responsible for providing pre-aggregated daily data (the
    /// tracker itself does not store per-day breakdowns).
    pub fn daily_trend(records: &[(String, f64, u64)]) -> Vec<DailySpend> {
        records
            .iter()
            .map(|(day, cost, reqs)| DailySpend {
                day: day.clone(),
                cost_usd: *cost,
                request_count: *reqs,
            })
            .collect()
    }

    /// Estimate the number of remaining turns within a given remaining budget
    /// based on the tracker's average cost per request so far.
    ///
    /// Returns `None` if no requests have been recorded yet.
    pub fn estimate_remaining_turns(tracker: &CostTracker, remaining_budget: f64) -> Option<u64> {
        let total_reqs = tracker.total_requests();
        if total_reqs == 0 {
            return None;
        }
        let avg = tracker.total_cost() / total_reqs as f64;
        if avg <= 0.0 {
            return None;
        }
        if remaining_budget <= 0.0 {
            return Some(0);
        }
        Some((remaining_budget / avg).floor() as u64)
    }

    /// Generate a formatted plain-text cost report.
    pub fn generate_report(tracker: &CostTracker) -> CostReport {
        let breakdown = Self::per_model_breakdown(tracker);

        let mut body = String::new();
        body.push_str(&format!(
            "Total: {}  ({} requests)\n",
            format_cost(tracker.total_cost()),
            tracker.total_requests()
        ));
        body.push_str("---\n");

        if breakdown.is_empty() {
            body.push_str("No model usage recorded.\n");
        } else {
            for item in &breakdown {
                body.push_str(&format!(
                    "{}: {} ({:.1}%) - {} reqs, {} in / {} out tokens\n",
                    item.model,
                    format_cost(item.cost_usd),
                    item.cost_percentage,
                    item.request_count,
                    item.input_tokens,
                    item.output_tokens,
                ));
            }
        }

        if let Some(budget) = tracker.budget() {
            let remaining = budget - tracker.total_cost();
            body.push_str("---\n");
            body.push_str(&format!("Budget: {}  Remaining: {}\n", format_cost(budget), format_cost(remaining)));
            if let Some(est) = Self::estimate_remaining_turns(tracker, remaining) {
                body.push_str(&format!("Estimated remaining turns: {}\n", est));
            }
        }

        CostReport {
            title: "Cost Report".to_string(),
            body,
        }
    }

    /// Compute total cost across multiple sessions.
    pub fn aggregate_cost(sessions: &[(String, CostTracker)]) -> f64 {
        sessions.iter().map(|(_, t)| t.total_cost()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cost::tracker::Usage;

    fn make_tracker_with_data() -> CostTracker {
        let mut t = CostTracker::with_budget(10.0);
        let u1 = Usage {
            input_tokens: 1000,
            output_tokens: 500,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
        };
        let u2 = Usage {
            input_tokens: 2000,
            output_tokens: 1000,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
        };
        t.add_usage("smartcode-sonnet-4-6", &u1);
        t.add_usage("smartcode-sonnet-4-6", &u2);
        t.add_usage("smartcode-haiku-4-5", &u1);
        t
    }

    #[test]
    fn test_per_model_breakdown_count() {
        let t = make_tracker_with_data();
        let bd = CostAnalytics::per_model_breakdown(&t);
        assert_eq!(bd.len(), 2);
    }

    #[test]
    fn test_per_model_breakdown_sorted_by_cost() {
        let t = make_tracker_with_data();
        let bd = CostAnalytics::per_model_breakdown(&t);
        assert!(bd[0].cost_usd >= bd[1].cost_usd);
    }

    #[test]
    fn test_per_model_breakdown_percentages_sum() {
        let t = make_tracker_with_data();
        let bd = CostAnalytics::per_model_breakdown(&t);
        let total_pct: f64 = bd.iter().map(|b| b.cost_percentage).sum();
        assert!((total_pct - 100.0).abs() < 0.1);
    }

    #[test]
    fn test_per_model_breakdown_tokens() {
        let t = make_tracker_with_data();
        let bd = CostAnalytics::per_model_breakdown(&t);
        let sonnet = bd.iter().find(|b| b.model.contains("sonnet")).unwrap();
        assert_eq!(sonnet.input_tokens, 3000);
        assert_eq!(sonnet.output_tokens, 1500);
        assert_eq!(sonnet.request_count, 2);
    }

    #[test]
    fn test_per_session_costs() {
        let t1 = make_tracker_with_data();
        let t2 = CostTracker::new();
        let sessions = vec![
            ("session-a".to_string(), t1),
            ("session-b".to_string(), t2),
        ];
        let sc = CostAnalytics::per_session_costs(&sessions);
        assert_eq!(sc.len(), 2);
        // First should be the one with higher cost
        assert_eq!(sc[0].session_id, "session-a");
        assert!(sc[0].total_cost > sc[1].total_cost);
    }

    #[test]
    fn test_daily_trend() {
        let records = vec![
            ("2025-04-07".to_string(), 1.5, 10u64),
            ("2025-04-08".to_string(), 2.3, 15),
            ("2025-04-09".to_string(), 0.8, 5),
        ];
        let trend = CostAnalytics::daily_trend(&records);
        assert_eq!(trend.len(), 3);
        assert_eq!(trend[0].day, "2025-04-07");
        assert!((trend[1].cost_usd - 2.3).abs() < f64::EPSILON);
        assert_eq!(trend[2].request_count, 5);
    }

    #[test]
    fn test_estimate_remaining_turns_with_budget() {
        let t = make_tracker_with_data();
        let remaining = t.remaining_budget().unwrap();
        let est = CostAnalytics::estimate_remaining_turns(&t, remaining);
        assert!(est.is_some());
        assert!(est.unwrap() > 0);
    }

    #[test]
    fn test_estimate_remaining_turns_no_requests() {
        let t = CostTracker::new();
        let est = CostAnalytics::estimate_remaining_turns(&t, 10.0);
        assert!(est.is_none());
    }

    #[test]
    fn test_estimate_remaining_turns_no_budget() {
        let t = make_tracker_with_data();
        let est = CostAnalytics::estimate_remaining_turns(&t, 0.0);
        assert_eq!(est, Some(0));
    }

    #[test]
    fn test_generate_report_contains_total() {
        let t = make_tracker_with_data();
        let report = CostAnalytics::generate_report(&t);
        assert_eq!(report.title, "Cost Report");
        assert!(report.body.contains("Total:"));
        assert!(report.body.contains("3 requests"));
    }

    #[test]
    fn test_generate_report_contains_models() {
        let t = make_tracker_with_data();
        let report = CostAnalytics::generate_report(&t);
        assert!(report.body.contains("sonnet"));
        assert!(report.body.contains("haiku"));
    }

    #[test]
    fn test_generate_report_contains_budget() {
        let t = make_tracker_with_data();
        let report = CostAnalytics::generate_report(&t);
        assert!(report.body.contains("Budget:"));
        assert!(report.body.contains("Remaining:"));
    }

    #[test]
    fn test_generate_report_empty_tracker() {
        let t = CostTracker::new();
        let report = CostAnalytics::generate_report(&t);
        assert!(report.body.contains("No model usage"));
    }

    #[test]
    fn test_aggregate_cost() {
        let t1 = make_tracker_with_data();
        let cost1 = t1.total_cost();
        let t2 = make_tracker_with_data();
        let cost2 = t2.total_cost();
        let sessions = vec![
            ("a".to_string(), t1),
            ("b".to_string(), t2),
        ];
        let agg = CostAnalytics::aggregate_cost(&sessions);
        assert!((agg - (cost1 + cost2)).abs() < 0.0001);
    }
}
