//! 大文件读取性能基准测试

use criterion::{black_box, criterion_group, criterion_main, Criterion, BenchmarkId};
use std::io::Write;

fn bench_line_counting(c: &mut Criterion) {
    let mut group = c.benchmark_group("line_counting");

    for line_count in [100, 1000, 10000] {
        let content: String = (0..line_count)
            .map(|i| format!("line {} content here with some padding text\n", i))
            .collect();

        group.bench_with_input(
            BenchmarkId::from_parameter(line_count),
            &content,
            |b, content| {
                b.iter(|| {
                    let count = content.lines().count();
                    black_box(count);
                })
            },
        );
    }
    group.finish();
}

fn bench_line_extraction(c: &mut Criterion) {
    let content: String = (0..10000)
        .map(|i| format!("line {} with code: let x = {};", i, i * 2))
        .collect::<Vec<_>>()
        .join("\n");

    c.bench_function("line_extraction/range_500_600", |b| {
        b.iter(|| {
            let lines: Vec<&str> = content.lines().skip(500).take(100).collect();
            black_box(lines);
        })
    });
}

fn bench_file_write_and_read(c: &mut Criterion) {
    let mut group = c.benchmark_group("file_io");

    for size_kb in [1, 10, 100] {
        let content = "x".repeat(size_kb * 1024);

        group.bench_with_input(
            BenchmarkId::new("write", size_kb),
            &content,
            |b, content| {
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("bench.txt");
                b.iter(|| {
                    let mut f = std::fs::File::create(&path).unwrap();
                    f.write_all(content.as_bytes()).unwrap();
                    black_box(&path);
                })
            },
        );

        group.bench_with_input(
            BenchmarkId::new("read", size_kb),
            &content,
            |b, content| {
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("bench.txt");
                std::fs::write(&path, content).unwrap();
                b.iter(|| {
                    let data = std::fs::read_to_string(&path).unwrap();
                    black_box(data);
                })
            },
        );
    }
    group.finish();
}

fn bench_utf8_processing(c: &mut Criterion) {
    let mixed = "Hello World 你好世界 こんにちは fn main() { let x = 42; }\n".repeat(1000);

    c.bench_function("utf8/char_count_mixed", |b| {
        b.iter(|| {
            let count = mixed.chars().count();
            black_box(count);
        })
    });
}

criterion_group!(
    benches,
    bench_line_counting,
    bench_line_extraction,
    bench_file_write_and_read,
    bench_utf8_processing,
);
criterion_main!(benches);
