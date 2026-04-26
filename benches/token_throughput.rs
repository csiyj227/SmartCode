//! Token 估算吞吐量基准测试

use criterion::{black_box, criterion_group, criterion_main, Criterion, BenchmarkId};
use smart_code::utils::tokens::estimate_tokens;
use smart_code::context::token_estimator::TokenEstimator;
use smart_code::utils::token_counter::TokenCounter;

fn bench_estimate_tokens_short(c: &mut Criterion) {
    let text = "Hello, world! This is a short test string for token estimation.";
    c.bench_function("estimate_tokens/short_text", |b| {
        b.iter(|| estimate_tokens(black_box(text)))
    });
}

fn bench_estimate_tokens_code(c: &mut Criterion) {
    let code = r#"
pub fn fibonacci(n: u64) -> u64 {
    if n <= 1 {
        return n;
    }
    let mut a = 0u64;
    let mut b = 1u64;
    for _ in 2..=n {
        let temp = a + b;
        a = b;
        b = temp;
    }
    b
}
"#;
    c.bench_function("estimate_tokens/rust_code", |b| {
        b.iter(|| estimate_tokens(black_box(code)))
    });
}

fn bench_estimate_tokens_scaling(c: &mut Criterion) {
    let base = "The quick brown fox jumps over the lazy dog. ";
    let mut group = c.benchmark_group("estimate_tokens_scaling");

    for size in [100, 1000, 10000] {
        let text = base.repeat(size / base.len() + 1);
        let text = &text[..size.min(text.len())];
        group.bench_with_input(BenchmarkId::from_parameter(size), &text, |b, input| {
            b.iter(|| estimate_tokens(black_box(input)))
        });
    }
    group.finish();
}

fn bench_token_estimator(c: &mut Criterion) {
    let estimator = TokenEstimator::new("smartcode");
    let text = "fn main() { println!(\"hello\"); }\n".repeat(100);
    c.bench_function("token_estimator/estimate_str", |b| {
        b.iter(|| estimator.estimate_str(black_box(&text)))
    });
}

fn bench_token_counter_heuristic(c: &mut Criterion) {
    let text = "This is a mix of English and 中文内容 for testing token estimation accuracy.";
    c.bench_function("token_counter/heuristic", |b| {
        b.iter(|| TokenCounter::estimate_heuristic(black_box(text)))
    });
}

criterion_group!(
    benches,
    bench_estimate_tokens_short,
    bench_estimate_tokens_code,
    bench_estimate_tokens_scaling,
    bench_token_estimator,
    bench_token_counter_heuristic,
);
criterion_main!(benches);
