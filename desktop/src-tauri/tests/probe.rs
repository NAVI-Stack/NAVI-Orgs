use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use paperclip_desktop_lib::probe::{check, classify, Probe};

#[test]
fn classify_requires_2xx_json_status() {
    assert_eq!(classify(200, r#"{"status":"ok"}"#), Probe::Reachable);
    assert!(matches!(classify(204, ""), Probe::Unreachable(_)));
    assert!(matches!(classify(503, r#"{"status":"ok"}"#), Probe::Unreachable(_)));
    assert!(matches!(classify(200, "<html>ok</html>"), Probe::Unreachable(_)));
    assert!(matches!(classify(200, r#"{"status":1}"#), Probe::Unreachable(_)));
}

fn serve(body: &'static str, status: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 1024];
        let _ = stream.read(&mut request);
        let response = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        stream.write_all(response.as_bytes()).unwrap();
    });
    format!("http://{addr}")
}

#[test]
fn check_uses_health_endpoint_and_handles_closed_port() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let good = serve(r#"{"status":"ok"}"#, "200 OK");
    assert_eq!(runtime.block_on(check(&good)), Probe::Reachable);
    let bad = serve("down", "503 Service Unavailable");
    assert!(matches!(runtime.block_on(check(&bad)), Probe::Unreachable(_)));
    let closed = "http://127.0.0.1:9";
    assert!(matches!(runtime.block_on(check(closed)), Probe::Unreachable(_)));
}
