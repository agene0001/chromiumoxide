//! Benchmark for command-pipeline throughput: sequential round-trips,
//! single-page bursts and multi-page bursts of cheap `evaluate` calls.
//!
//! Run with `cargo run --release --example bench-throughput`.
use std::time::Instant;

use chromiumoxide::browser::{Browser, BrowserConfig};
use futures::StreamExt;
use futures::future::join_all;

async fn drain<T, E: std::fmt::Debug>(results: Vec<Result<T, E>>) -> usize {
    let n = results.len();
    for r in results {
        r.unwrap();
    }
    n
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (mut browser, mut handler) = Browser::launch(BrowserConfig::builder().build()?).await?;
    let handle = tokio::spawn(async move { while handler.next().await.is_some() {} });

    let page = browser.new_page("about:blank").await?;

    // warmup
    for _ in 0..50 {
        page.evaluate("1+1").await?;
    }

    for rep in 1..=3 {
        // 1) sequential: 500 dependent round-trips on one page
        let n = 500u32;
        let t = Instant::now();
        for _ in 0..n {
            page.evaluate("1+1").await?;
        }
        let seq = t.elapsed();

        // 2) burst: 1000 concurrent evaluates on one page
        let t = Instant::now();
        let n_burst = drain(join_all((0..1000).map(|_| page.evaluate("1+1"))).await).await;
        let burst = t.elapsed();

        println!(
            "rep{rep} sequential: {:>7.1} cmds/s | single-page burst: {:>7.1} cmds/s",
            n as f64 / seq.as_secs_f64(),
            n_burst as f64 / burst.as_secs_f64(),
        );
    }

    // 3) multi-page burst: 8 pages x 250 concurrent evaluates
    let mut pages = Vec::new();
    for _ in 0..8 {
        pages.push(browser.new_page("about:blank").await?);
    }
    for rep in 1..=3 {
        let t = Instant::now();
        let n = drain(
            join_all(
                pages
                    .iter()
                    .flat_map(|p| (0..250).map(move |_| p.evaluate("1+1"))),
            )
            .await,
        )
        .await;
        let multi = t.elapsed();
        println!(
            "rep{rep} multi-page burst (8x250): {:>7.1} cmds/s",
            n as f64 / multi.as_secs_f64()
        );
    }

    browser.close().await?;
    let _ = handle.await;
    Ok(())
}
