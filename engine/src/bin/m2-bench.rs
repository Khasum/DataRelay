use datarelay_engine::benchmark_frame_queue;

#[tokio::main]
async fn main() {
    let mut iterations = 10_000usize;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--iterations" {
            iterations = args
                .next()
                .and_then(|value| value.parse().ok())
                .unwrap_or(iterations);
        }
    }
    let benchmark = benchmark_frame_queue(iterations).await;
    println!(
        "{}",
        serde_json::to_string(&benchmark).expect("serialize benchmark")
    );
}
