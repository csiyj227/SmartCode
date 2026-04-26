//! 消息管道处理速度基准测试

use criterion::{black_box, criterion_group, criterion_main, Criterion, BenchmarkId};
use smart_code::bridge::messaging::*;
use smart_code::bridge::flush_gate::*;
use serde_json::json;

fn bench_message_enqueue(c: &mut Criterion) {
    c.bench_function("message_queue/enqueue_100", |b| {
        b.iter(|| {
            let mut queue = MessageQueue::new(1000);
            for i in 0..100 {
                let msg = QueuedMessage::new(format!("msg-{}", i), json!({"seq": i}));
                queue.enqueue_outbound(msg).unwrap();
            }
            black_box(&queue);
        })
    });
}

fn bench_message_drain(c: &mut Criterion) {
    let mut group = c.benchmark_group("message_queue/drain");

    for count in [10, 100, 500] {
        group.bench_with_input(BenchmarkId::from_parameter(count), &count, |b, &count| {
            b.iter_batched(
                || {
                    let mut queue = MessageQueue::new(1000);
                    for i in 0..count {
                        let msg = QueuedMessage::new(format!("msg-{}", i), json!({"seq": i}));
                        queue.enqueue_outbound(msg).unwrap();
                    }
                    queue
                },
                |mut queue| {
                    let batch = queue.drain_outbound(count);
                    black_box(batch);
                },
                criterion::BatchSize::SmallInput,
            )
        });
    }
    group.finish();
}

fn bench_priority_queue_ordering(c: &mut Criterion) {
    c.bench_function("message_queue/priority_ordering_50", |b| {
        b.iter_batched(
            || {
                let mut queue = MessageQueue::new(1000);
                for i in 0..50 {
                    let priority = match i % 3 {
                        0 => MessagePriority::Low,
                        1 => MessagePriority::Normal,
                        _ => MessagePriority::Critical,
                    };
                    queue
                        .enqueue_outbound(
                            QueuedMessage::new(format!("msg-{}", i), json!({}))
                                .with_priority(priority),
                        )
                        .unwrap();
                }
                queue
            },
            |mut queue| {
                let batch = queue.drain_outbound(50);
                black_box(batch);
            },
            criterion::BatchSize::SmallInput,
        )
    });
}

fn bench_flush_gate_decisions(c: &mut Criterion) {
    c.bench_function("flush_gate/1000_decisions", |b| {
        b.iter(|| {
            let config = FlushConfig {
                max_batch_size: 10,
                ..Default::default()
            };
            let mut gate = FlushGate::new(config);
            let mut flush_count = 0u32;
            for _ in 0..1000 {
                if gate.on_message() == FlushDecision::FlushNow {
                    gate.on_flush();
                    flush_count += 1;
                }
            }
            black_box(flush_count);
        })
    });
}

criterion_group!(
    benches,
    bench_message_enqueue,
    bench_message_drain,
    bench_priority_queue_ordering,
    bench_flush_gate_decisions,
);
criterion_main!(benches);
