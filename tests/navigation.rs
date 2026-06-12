use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use chromiumoxide::{BrowserConfig, LifecycleEvent};

use crate::test_config;

/// Serves a page whose `DOMContentLoaded` fires immediately but whose `load`
/// event never fires, because it contains an image request that is never
/// answered.
fn serve_hanging_load_page() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        // keep the hanging sockets open for the lifetime of the test process,
        // closing them would complete the image request and fire `load`
        let mut open = Vec::new();
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut buf = [0u8; 1024];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            if req.starts_with("GET /hang") {
                open.push(stream);
            } else {
                let body = "<html><head><title>dcl-test</title></head>\
                            <body><img src=\"/hang\"></body></html>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        }
    });
    format!("http://{addr}/")
}

#[tokio::test]
async fn test_goto_domcontentloaded_does_not_wait_for_subresources() {
    let url = serve_hanging_load_page();
    test_config(
        BrowserConfig::builder()
            .navigation_lifecycle(LifecycleEvent::DomcontentLoaded)
            .build()
            .unwrap(),
        async move |browser| {
            let page = browser.new_page("about:blank").await.unwrap();
            let start = Instant::now();
            page.goto(url).await.unwrap();
            // the hanging <img> blocks `load` forever, so returning quickly
            // proves the navigation only waited for `DOMContentLoaded`
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "goto should not wait for the hanging subresource"
            );
            let title = page.get_title().await.unwrap().unwrap();
            assert_eq!(title, "dcl-test");
        },
    )
    .await;
}

#[tokio::test]
async fn test_wait_for_navigation_timeout() {
    let url = serve_hanging_load_page();
    test_config(
        BrowserConfig::builder()
            .request_timeout(Duration::from_secs(2))
            .build()
            .unwrap(),
        async move |browser| {
            let page = browser.new_page("about:blank").await.unwrap();
            // kick off a navigation that never finishes loading
            page.evaluate(format!("window.location.href = '{url}'"))
                .await
                .unwrap();
            // give the frame time to enter the loading state
            tokio::time::sleep(Duration::from_secs(1)).await;

            let start = Instant::now();
            let res = page.wait_for_navigation().await;
            assert!(res.is_err(), "expected wait_for_navigation to time out");
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "wait_for_navigation should respect the configured request timeout"
            );
        },
    )
    .await;
}
