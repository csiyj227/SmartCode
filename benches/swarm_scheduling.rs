//! Swarm 并发调度延迟基准测试

use criterion::{black_box, criterion_group, criterion_main, Criterion, BenchmarkId};
use smart_code::swarm::types::*;
use smart_code::swarm::registry::TeammateRegistry;
use std::path::PathBuf;

fn bench_registry_register(c: &mut Criterion) {
    c.bench_function("swarm/register_10_teammates", |b| {
        b.iter(|| {
            let mut registry = TeammateRegistry::new();
            registry.create_team("bench-team", "leader", &PathBuf::from("/tmp/bench.json"));

            for i in 0..10 {
                let state = TeammateState {
                    name: format!("worker-{}", i),
                    agent_type: Some("coder".to_string()),
                    color: Some(format!("#{:06x}", i * 111111)),
                    pane_id: None,
                    cwd: "/tmp".to_string(),
                    worktree_path: None,
                    spawned_at: 0,
                    backend_type: BackendType::InProcess,
                };
                registry.register_teammate(&format!("worker-{}@bench", i), state);
            }
            black_box(&registry);
        })
    });
}

fn bench_registry_lookup(c: &mut Criterion) {
    let mut registry = TeammateRegistry::new();
    registry.create_team("bench-team", "leader", &PathBuf::from("/tmp/bench.json"));

    for i in 0..50 {
        let state = TeammateState {
            name: format!("worker-{}", i),
            agent_type: None,
            color: None,
            pane_id: None,
            cwd: "/tmp".to_string(),
            worktree_path: None,
            spawned_at: 0,
            backend_type: BackendType::InProcess,
        };
        registry.register_teammate(&format!("worker-{}@bench", i), state);
    }

    c.bench_function("swarm/lookup_teammate", |b| {
        b.iter(|| {
            let found = registry.context.teammates.get("worker-25@bench");
            black_box(found);
        })
    });
}

fn bench_message_serialization(c: &mut Criterion) {
    let mut group = c.benchmark_group("swarm/message_serde");

    let msg = TeammateMessage {
        from: "worker-1".to_string(),
        text: "Task completed successfully with all tests passing".to_string(),
        timestamp: 1700000000,
        color: Some("blue".to_string()),
        summary: Some("Task done, tests pass".to_string()),
        read: false,
    };

    group.bench_function("serialize", |b| {
        b.iter(|| {
            let json = serde_json::to_string(black_box(&msg)).unwrap();
            black_box(json);
        })
    });

    let json = serde_json::to_string(&msg).unwrap();
    group.bench_function("deserialize", |b| {
        b.iter(|| {
            let deserialized: TeammateMessage =
                serde_json::from_str(black_box(&json)).unwrap();
            black_box(deserialized);
        })
    });

    group.finish();
}

fn bench_spawn_config_creation(c: &mut Criterion) {
    let mut group = c.benchmark_group("swarm/spawn_config");

    for count in [1, 10, 50] {
        group.bench_with_input(
            BenchmarkId::from_parameter(count),
            &count,
            |b, &count| {
                b.iter(|| {
                    let configs: Vec<TeammateSpawnConfig> = (0..count)
                        .map(|i| TeammateSpawnConfig {
                            identity: TeammateIdentity {
                                name: format!("agent-{}", i),
                                team_name: "bench-team".to_string(),
                                color: Some("green".to_string()),
                                plan_mode_required: false,
                                parent_session_id: None,
                            },
                            prompt: format!("Complete task {}", i),
                            cwd: "/project".to_string(),
                            model: None,
                            agent_type: None,
                            system_prompt: None,
                            worktree_path: None,
                        })
                        .collect();
                    black_box(configs);
                })
            },
        );
    }
    group.finish();
}

criterion_group!(
    benches,
    bench_registry_register,
    bench_registry_lookup,
    bench_message_serialization,
    bench_spawn_config_creation,
);
criterion_main!(benches);
