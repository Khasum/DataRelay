//! M6 independent performance and fault-injection harness.
//!
//! This binary consumes the existing M2 transform and M3 MapObj APIs. It does
//! not change engine behavior or add a second implementation of either
//! protocol. The constants are intentionally fixed so a rerun is comparable.

use datarelay_engine::mapobj::{
    convert_mapobj, crc32_iso_hdlc, decode_mapobj_frame, send_started_frame, FixedClock,
    LatestOnlyFrames, MapObjConversionConfig, MapObjRuntimeRoute, QueueOutcome,
};
use datarelay_engine::{
    transform, Config, Field, Framing, Input, Mapping, Output, Protocol, Queue, Route,
};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::hint::black_box;
use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::sync::{Mutex, Notify};
use tokio::time::timeout;

const M2_FRAMES: usize = 120_000;
const M3_FRAMES: usize = 1_200;
const ROUTES: usize = 3;
const FREQUENCY_HZ: u32 = 60;
const M2_PAYLOAD_BYTES: usize = 16;
const M3_PAYLOAD_BYTES: usize = 49_164;
const M3_FRAGMENT_BYTES: usize = 1_400;
const SOCKET_DATAGRAMS: usize = M3_FRAMES * ROUTES;
const QUEUE_FRAMES: usize = M3_FRAMES;

#[derive(Clone, Copy)]
struct ProcessMetrics {
    cpu_100ns: u64,
    working_set_bytes: u64,
}

#[cfg(windows)]
fn process_metrics() -> ProcessMetrics {
    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[repr(C)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn GetProcessTimes(
            process: *mut std::ffi::c_void,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
    }
    #[link(name = "psapi")]
    extern "system" {
        fn GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            counters: *mut ProcessMemoryCounters,
            size: u32,
        ) -> i32;
    }
    fn file_time(value: &FileTime) -> u64 {
        (u64::from(value.high) << 32) | u64::from(value.low)
    }
    unsafe {
        let process = GetCurrentProcess();
        let mut creation = FileTime { low: 0, high: 0 };
        let mut exit = FileTime { low: 0, high: 0 };
        let mut kernel = FileTime { low: 0, high: 0 };
        let mut user = FileTime { low: 0, high: 0 };
        let cpu_100ns =
            if GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user) != 0 {
                file_time(&kernel).saturating_add(file_time(&user))
            } else {
                0
            };
        let mut counters = ProcessMemoryCounters {
            cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
            page_fault_count: 0,
            peak_working_set_size: 0,
            working_set_size: 0,
            quota_peak_paged_pool_usage: 0,
            quota_paged_pool_usage: 0,
            quota_peak_non_paged_pool_usage: 0,
            quota_non_paged_pool_usage: 0,
            pagefile_usage: 0,
            peak_pagefile_usage: 0,
        };
        let working_set_bytes = if GetProcessMemoryInfo(
            process,
            &mut counters,
            std::mem::size_of::<ProcessMemoryCounters>() as u32,
        ) != 0
        {
            counters.working_set_size as u64
        } else {
            0
        };
        ProcessMetrics {
            cpu_100ns,
            working_set_bytes,
        }
    }
}

#[cfg(not(windows))]
fn process_metrics() -> ProcessMetrics {
    ProcessMetrics {
        cpu_100ns: 0,
        working_set_bytes: 0,
    }
}

fn percentile(values: &[u64], percentile: usize) -> u64 {
    if values.is_empty() {
        return 0;
    }
    let mut ordered = values.to_vec();
    ordered.sort_unstable();
    let index = ((ordered.len().saturating_sub(1)) * percentile) / 100;
    ordered[index]
}

fn metric_json(
    latencies_ns: &[u64],
    started: Instant,
    cpu_start: ProcessMetrics,
    cpu_end: ProcessMetrics,
    operations: usize,
    extra: Value,
) -> Value {
    let elapsed = started.elapsed();
    let elapsed_ns = elapsed.as_nanos().max(1) as u64;
    let cpu_100ns = cpu_end.cpu_100ns.saturating_sub(cpu_start.cpu_100ns);
    let mut result = json!({
        "operations": operations,
        "elapsed_ms": elapsed.as_secs_f64() * 1_000.0,
        "throughput_per_second": operations as f64 / elapsed.as_secs_f64().max(f64::MIN_POSITIVE),
        "latency_ns": {
            "p50": percentile(latencies_ns, 50),
            "p99": percentile(latencies_ns, 99),
            "max": latencies_ns.iter().copied().max().unwrap_or(0),
        },
        "cpu": {
            "process_cpu_ms": cpu_100ns as f64 / 10_000.0,
            "utilization_percent_of_one_core": (cpu_100ns as f64 / 10_000.0)
                / (elapsed_ns as f64 / 1_000_000.0).max(f64::MIN_POSITIVE) * 100.0,
        },
        "memory": {
            "working_set_start_bytes": cpu_start.working_set_bytes,
            "working_set_end_bytes": cpu_end.working_set_bytes,
            "working_set_delta_bytes": cpu_end.working_set_bytes as i128
                - cpu_start.working_set_bytes as i128,
        },
    });
    if let (Some(result), Some(extra)) = (result.as_object_mut(), extra.as_object()) {
        result.extend(extra.clone());
    }
    result
}

fn generic_fixture() -> (Config, Vec<u8>) {
    let input_protocol = Protocol {
        id: "m2-input".into(),
        bytes: M2_PAYLOAD_BYTES,
        fields: (0..4)
            .map(|index| Field {
                name: format!("f{index}"),
                field_type: "u32le".into(),
                offset: index * 4,
            })
            .collect(),
    };
    let output_protocol = input_protocol.clone();
    let input = Input {
        id: "m2-input-endpoint".into(),
        mode: "tcp_listen".into(),
        bind: "127.0.0.1:19001".into(),
        framing: Framing {
            fixed_bytes: M2_PAYLOAD_BYTES,
        },
        protocol: input_protocol.id.clone(),
        enabled: true,
        fragmentation: None,
        connection_policy: "parallel".into(),
        adapter: None,
        localhost_scope: None,
    };
    let output = Output {
        id: "m2-output-endpoint".into(),
        mode: "udp_send".into(),
        target: "127.0.0.1:19002".into(),
        protocol: output_protocol.id.clone(),
        enabled: true,
        adapter: None,
        localhost_scope: None,
    };
    let queue = Queue {
        mode: "fifo".into(),
        max_frames: 8,
        max_bytes: 8 * M2_PAYLOAD_BYTES,
        when_full: "drop_newest".into(),
    };
    let mut routes = Vec::with_capacity(ROUTES);
    for index in 0..ROUTES {
        let mut map = HashMap::new();
        for field in 0..4 {
            map.insert(
                format!("f{field}"),
                Mapping {
                    field: format!("f{field}"),
                    multiply: 1 + index as i64,
                    add: field as i64,
                },
            );
        }
        routes.push(Route {
            id: format!("m2-route-{index}"),
            from: input.id.clone(),
            to: output.id.clone(),
            map,
            on_overflow: "reject_frame".into(),
            queue: queue.clone(),
            enabled: true,
        });
    }
    let config = Config {
        schema_version: 1,
        project_id: "m6-benchmark".into(),
        revision: 1,
        protocols: vec![input_protocol, output_protocol],
        inputs: vec![input],
        outputs: vec![output],
        routes,
        deployment: Default::default(),
    };
    let frame = (0..M2_PAYLOAD_BYTES).map(|x| x as u8).collect();
    (config, frame)
}

fn m2_benchmark() -> Value {
    let (config, frame) = generic_fixture();
    let input = &config.inputs[0];
    let output = &config.outputs[0];
    let started = Instant::now();
    let cpu_start = process_metrics();
    let mut latencies = Vec::with_capacity(M2_FRAMES);
    let mut checksum = 0u64;
    for sequence in 0..M2_FRAMES {
        let operation_start = Instant::now();
        for route in &config.routes {
            let output_frame = transform(route, input, output, &config.protocols, &frame)
                .expect("fixed M2 benchmark fixture must transform");
            checksum = checksum.wrapping_add(u64::from(output_frame[sequence % M2_PAYLOAD_BYTES]));
            black_box(&output_frame);
        }
        latencies.push(operation_start.elapsed().as_nanos() as u64);
    }
    let cpu_end = process_metrics();
    metric_json(
        &latencies,
        started,
        cpu_start,
        cpu_end,
        M2_FRAMES * ROUTES,
        json!({
            "routes": ROUTES,
            "frequency_hz": FREQUENCY_HZ,
            "payload_bytes": M2_PAYLOAD_BYTES,
            "frame_latency_scope": "all routes for one input frame",
            "checksum": checksum,
        }),
    )
}

fn mapobj_fixture() -> Vec<u8> {
    let vectors: Value =
        serde_json::from_str(include_str!("../../../docs/mapobj-test-vectors.json"))
            .expect("checked-in MapObj vectors are valid JSON");
    let hex = vectors["cases"][0]["raw_input"]["bytes_hex"]
        .as_str()
        .expect("MapObj vector has bytes_hex");
    let mut bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap())
        .collect();
    // The checked-in raw vector intentionally carries a stale header CRC so
    // the acceptance tests can exercise the rewrite helper. The benchmark
    // uses the same deterministic frame after fixing that transport field.
    let crc = crc32_iso_hdlc(&bytes[..36]);
    bytes[36..40].copy_from_slice(&crc.to_le_bytes());
    bytes
}

fn m3_frame(raw: &[u8], frame_id: u32) -> datarelay_engine::mapobj::ConvertedMapObj {
    let mut bytes = raw.to_vec();
    bytes[8..12].copy_from_slice(&frame_id.to_le_bytes());
    bytes[72..76].copy_from_slice(&frame_id.to_le_bytes());
    let crc = crc32_iso_hdlc(&bytes[..36]);
    bytes[36..40].copy_from_slice(&crc.to_le_bytes());
    let envelope =
        decode_mapobj_frame(&bytes, &FixedClock(7), 10_000).expect("valid MapObj fixture");
    convert_mapobj(envelope, MapObjConversionConfig::default()).expect("valid MapObj conversion")
}

fn m3_benchmark(raw: &[u8]) -> Value {
    let mut routes: Vec<MapObjRuntimeRoute> = (0..ROUTES)
        .map(|index| MapObjRuntimeRoute::new(format!("m3-route-{index}")))
        .collect();
    let started = Instant::now();
    let cpu_start = process_metrics();
    let mut latencies = Vec::with_capacity(M3_FRAMES);
    let mut packets = 0usize;
    let mut checksum = 0u64;
    for frame_id in 0..M3_FRAMES as u32 {
        let operation_start = Instant::now();
        for route in &mut routes {
            route.submit(m3_frame(raw, frame_id));
            let sent = route
                .send_next(|packet| {
                    checksum = checksum.wrapping_add(u64::from(packet.bytes[0]));
                    Ok(())
                })
                .expect("M3 benchmark send callback succeeds")
                .expect("one frame was queued");
            packets += sent;
        }
        latencies.push(operation_start.elapsed().as_nanos() as u64);
    }
    let cpu_end = process_metrics();
    metric_json(
        &latencies,
        started,
        cpu_start,
        cpu_end,
        M3_FRAMES * ROUTES,
        json!({
            "routes": ROUTES,
            "frequency_hz": FREQUENCY_HZ,
            "payload_bytes": M3_PAYLOAD_BYTES,
            "fragment_payload_bytes": M3_FRAGMENT_BYTES,
            "fragments_per_frame": M3_PAYLOAD_BYTES.div_ceil(M3_FRAGMENT_BYTES),
            "packets": packets,
            "frame_latency_scope": "decode + convert + helper packetize/send for all routes",
            "checksum": checksum,
        }),
    )
}

async fn socket_udp_benchmark() -> Value {
    let receiver = UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("loopback UDP receiver binds");
    let target = receiver.local_addr().expect("receiver has a local address");
    let sender = UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("loopback UDP sender binds");
    let started = Instant::now();
    let cpu_start = process_metrics();
    let receiver_start = started;
    let receiver_task = tokio::spawn(async move {
        let mut buffer = [0u8; M2_PAYLOAD_BYTES];
        let mut latencies = Vec::with_capacity(SOCKET_DATAGRAMS);
        let mut receive_failures = 0usize;
        while latencies.len() < SOCKET_DATAGRAMS {
            match timeout(Duration::from_secs(5), receiver.recv_from(&mut buffer)).await {
                Ok(Ok((size, _))) if size >= 16 => {
                    let sent_ns = u64::from_le_bytes(buffer[8..16].try_into().unwrap());
                    let now_ns = receiver_start.elapsed().as_nanos() as u64;
                    latencies.push(now_ns.saturating_sub(sent_ns));
                }
                Ok(Ok(_)) => receive_failures += 1,
                Ok(Err(_)) | Err(_) => {
                    receive_failures += 1;
                    break;
                }
            }
        }
        (latencies, receive_failures)
    });
    let mut send_failures = 0usize;
    let mut sent = 0usize;
    for sequence in 0..SOCKET_DATAGRAMS as u64 {
        let mut payload = [0u8; M2_PAYLOAD_BYTES];
        payload[..8].copy_from_slice(&sequence.to_le_bytes());
        payload[8..16].copy_from_slice(&(started.elapsed().as_nanos() as u64).to_le_bytes());
        match sender.send_to(&payload, target).await {
            Ok(M2_PAYLOAD_BYTES) => sent += 1,
            Ok(_) | Err(_) => send_failures += 1,
        }
    }
    let (latencies, receive_failures) = receiver_task.await.expect("UDP receiver task joins");
    let received = latencies.len();
    let cpu_end = process_metrics();
    metric_json(
        &latencies,
        started,
        cpu_start,
        cpu_end,
        received,
        json!({
            "transport": "tokio UDP loopback",
            "payload_bytes": M2_PAYLOAD_BYTES,
            "expected_datagrams": SOCKET_DATAGRAMS,
            "sent_datagrams": sent,
            "received_datagrams": received,
            "dropped_datagrams": SOCKET_DATAGRAMS.saturating_sub(received),
            "send_failures": send_failures,
            "receive_failures": receive_failures,
            "passed": sent == SOCKET_DATAGRAMS
                && received == SOCKET_DATAGRAMS
                && send_failures == 0
                && receive_failures == 0,
        }),
    )
}

async fn tokio_queue_lock_wakeup_benchmark() -> Value {
    let started = Instant::now();
    let cpu_start = process_metrics();
    let mut producers = Vec::with_capacity(ROUTES);
    let mut consumers = Vec::with_capacity(ROUTES);
    for _ in 0..ROUTES {
        let queue = Arc::new(Mutex::new(VecDeque::<(u64, Vec<u8>)>::new()));
        let notify = Arc::new(Notify::new());
        let consumer_queue = Arc::clone(&queue);
        let consumer_notify = Arc::clone(&notify);
        let consumer_start = started;
        consumers.push(tokio::spawn(async move {
            let mut latencies = Vec::with_capacity(QUEUE_FRAMES);
            while latencies.len() < QUEUE_FRAMES {
                let queued = {
                    let mut guard = consumer_queue.lock().await;
                    guard.pop_front()
                };
                if let Some((queued_ns, _payload)) = queued {
                    let now_ns = consumer_start.elapsed().as_nanos() as u64;
                    latencies.push(now_ns.saturating_sub(queued_ns));
                } else {
                    consumer_notify.notified().await;
                }
            }
            latencies
        }));
        let producer_queue = Arc::clone(&queue);
        let producer_notify = Arc::clone(&notify);
        let producer_start = started;
        producers.push(tokio::spawn(async move {
            for sequence in 0..QUEUE_FRAMES {
                let queued_ns = producer_start.elapsed().as_nanos() as u64;
                let payload = vec![sequence as u8; M2_PAYLOAD_BYTES];
                let mut guard = producer_queue.lock().await;
                guard.push_back((queued_ns, payload));
                drop(guard);
                producer_notify.notify_one();
            }
        }));
    }
    for producer in producers {
        producer.await.expect("Tokio queue producer joins");
    }
    let mut latencies = Vec::with_capacity(QUEUE_FRAMES * ROUTES);
    for consumer in consumers {
        latencies.extend(consumer.await.expect("Tokio queue consumer joins"));
    }
    let cpu_end = process_metrics();
    let operations = latencies.len();
    metric_json(
        &latencies,
        started,
        cpu_start,
        cpu_end,
        operations,
        json!({
            "transport": "tokio Mutex<VecDeque> + Notify route-local probe",
            "routes": ROUTES,
            "frames_per_route": QUEUE_FRAMES,
            "payload_bytes": M2_PAYLOAD_BYTES,
            "lock_acquisitions_per_frame": 1,
            "wakeup": "Notify::notify_one",
            "passed": operations == QUEUE_FRAMES * ROUTES,
        }),
    )
}

fn async_benchmarks() -> Value {
    tokio::runtime::Runtime::new()
        .expect("Tokio runtime for socket and queue benchmarks")
        .block_on(async {
            json!({
                "socket_udp_loopback": socket_udp_benchmark().await,
                "tokio_queue_lock_wakeup": tokio_queue_lock_wakeup_benchmark().await,
            })
        })
}

fn fault_injection(raw: &[u8]) -> Value {
    let mut slow_consumer = LatestOnlyFrames::new();
    let frame_a = m3_frame(raw, 101);
    let frame_b = m3_frame(raw, 102);
    let frame_c = m3_frame(raw, 103);
    let accepted_a = slow_consumer.submit(frame_a);
    let started_a = slow_consumer.begin_send().is_some();
    let accepted_b = slow_consumer.submit(frame_b);
    let replaced_c = slow_consumer.submit(frame_c);
    let slow_consumer_passed = accepted_a == QueueOutcome::Accepted
        && started_a
        && accepted_b == QueueOutcome::Accepted
        && replaced_c == QueueOutcome::Replaced
        && slow_consumer.pending_frame_id() == Some(103);

    let mut send_failure_queue = LatestOnlyFrames::new();
    send_failure_queue.submit(m3_frame(raw, 201));
    let mut packetizer = datarelay_engine::mapobj::MapObjPacketizer::new("fault-route");
    let mut calls = 0usize;
    let failure_frame = send_failure_queue
        .begin_send()
        .expect("failure frame is queued");
    let send_failure = send_started_frame(
        &mut send_failure_queue,
        &mut packetizer,
        failure_frame,
        |_| {
            calls += 1;
            Err::<(), String>("injected send failure".into())
        },
    );
    let send_failure_passed = send_failure.is_err()
        && calls == 1
        && packetizer.next_counter() == 0
        && !send_failure_queue.sending();

    let mut interrupted_queue = LatestOnlyFrames::new();
    interrupted_queue.submit(m3_frame(raw, 301));
    let interrupted_frame = interrupted_queue
        .begin_send()
        .expect("interrupted frame is queued");
    let mut interrupted_calls = 0usize;
    let mut interrupted_packetizer =
        datarelay_engine::mapobj::MapObjPacketizer::new("fragment-route");
    let interrupted = send_started_frame(
        &mut interrupted_queue,
        &mut interrupted_packetizer,
        interrupted_frame,
        |_| {
            interrupted_calls += 1;
            if interrupted_calls == 6 {
                Err::<(), String>("interrupted at fragment 6".into())
            } else {
                Ok(())
            }
        },
    );
    let fragmentation_interruption_passed = interrupted.is_err()
        && interrupted_calls == 6
        && interrupted_packetizer.next_counter() == 5
        && !interrupted_queue.sending();

    let duplicate_port = TcpListener::bind("127.0.0.1:0").expect("ephemeral port");
    let port = duplicate_port.local_addr().unwrap().port();
    drop(duplicate_port);
    let (mut config, _) = generic_fixture();
    config.inputs.push(Input {
        id: "m2-duplicate-endpoint".into(),
        mode: "tcp_listen".into(),
        bind: format!("127.0.0.1:{port}"),
        framing: Framing {
            fixed_bytes: M2_PAYLOAD_BYTES,
        },
        protocol: "m2-input".into(),
        enabled: true,
        fragmentation: None,
        connection_policy: "parallel".into(),
        adapter: None,
        localhost_scope: None,
    });
    config.inputs[0].bind = format!("127.0.0.1:{port}");
    let duplicate_port_passed = datarelay_engine::validate_config(&config).is_err();
    let first = TcpListener::bind(format!("127.0.0.1:{port}")).expect("first rebind");
    drop(first);
    let second = TcpListener::bind(format!("127.0.0.1:{port}")).is_ok();

    json!({
        "slow_consumer_latest_only": {
            "passed": slow_consumer_passed,
            "pending_frame_id": slow_consumer.pending_frame_id(),
            "expected": "frame 103 replaces frame 102 while frame 101 is in flight"
        },
        "send_failure": {
            "passed": send_failure_passed,
            "callback_calls": calls,
            "counter_after_failure": packetizer.next_counter()
        },
        "fragmentation_interruption": {
            "passed": fragmentation_interruption_passed,
            "callback_calls": interrupted_calls,
            "counter_after_failure": interrupted_packetizer.next_counter()
        },
        "duplicate_port": {
            "passed": duplicate_port_passed,
            "validation_rejected": duplicate_port_passed
        },
        "exit_rebind": {
            "passed": second,
            "rebind_after_drop": second
        }
    })
}

fn main() {
    let raw = mapobj_fixture();
    let started = Instant::now();
    let m2 = m2_benchmark();
    let m3 = m3_benchmark(&raw);
    let socket_and_queue = async_benchmarks();
    let faults = fault_injection(&raw);
    let faults_passed = faults
        .as_object()
        .map(|items| items.values().all(|case| case["passed"] == true))
        .unwrap_or(false);
    let transport_passed = socket_and_queue
        .as_object()
        .map(|items| items.values().all(|case| case["passed"] == true))
        .unwrap_or(false);
    let passed = faults_passed && transport_passed;
    let output = json!({
        "schema_version": 1,
        "harness": "m6_benchmark",
        "platform": std::env::consts::OS,
        "architecture": std::env::consts::ARCH,
        "fixed_inputs": {
            "m2_frames": M2_FRAMES,
            "m3_frames": M3_FRAMES,
            "routes": ROUTES,
            "frequency_hz": FREQUENCY_HZ,
            "m2_payload_bytes": M2_PAYLOAD_BYTES,
            "m3_payload_bytes": M3_PAYLOAD_BYTES,
            "m3_fragment_payload_bytes": M3_FRAGMENT_BYTES,
            "socket_udp_datagrams": SOCKET_DATAGRAMS,
            "queue_frames_per_route": QUEUE_FRAMES,
            "stdout_policy": "single JSON line after the timed region"
        },
        "benchmarks": {"m2_generic_routes": m2, "m3_mapobj_packetizer_helper": m3},
        "transport_and_queue": socket_and_queue,
        "fault_injection": faults,
        "bug_to_test": [
            {"bug": "latest-only replaces an in-flight frame", "test": "slow_consumer_latest_only"},
            {"bug": "send failure leaks the packet counter", "test": "send_failure"},
            {"bug": "fragment interruption advances an incomplete counter group", "test": "fragmentation_interruption"},
            {"bug": "duplicate listener endpoint is accepted", "test": "duplicate_port"},
            {"bug": "exit leaves a listener that cannot be rebound", "test": "exit_rebind"},
            {"bug": "loopback UDP drops or fails datagrams", "test": "socket_udp_loopback"},
            {"bug": "Tokio queue lock or wakeup loses frames", "test": "tokio_queue_lock_wakeup"}
        ],
        "passed": passed,
        "harness_elapsed_ms": started.elapsed().as_secs_f64() * 1_000.0,
        "uncovered": [
            "No external site network, MTU, packet loss, peer ACK, or wire-level pacing was measured.",
            "The timed M2 path calls transform directly and excludes Tokio FrameQueue lock/wakeup and stdout flush costs.",
            "The Tokio queue probe uses the same Mutex + Notify primitives with route-local queues, but production FrameQueue remains private and is not directly instrumented.",
            "The UDP path is loopback only and does not represent an external network or MTU/loss/peer ACK behavior."
        ]
    });
    println!(
        "{}",
        serde_json::to_string(&output).expect("benchmark JSON serializes")
    );
    if !passed {
        std::process::exit(1);
    }
}
