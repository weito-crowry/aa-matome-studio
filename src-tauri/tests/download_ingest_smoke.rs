use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use aa_matome_studio_lib::application::{project, source, AppState};

#[test]
fn downloads_ingests_and_persists_from_an_index_url() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local fixture server");
    let address = listener.local_addr().expect("fixture address");
    let server = thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().expect("accept fixture request");
            let mut request = [0_u8; 2048];
            let length = stream.read(&mut request).expect("read request");
            let request = String::from_utf8_lossy(&request[..length]);
            let body = if request.starts_with("GET /index.html ") {
                r#"<html><body><a href="/thread.html">テストスレッド</a></body></html>"#
            } else {
                r#"<!doctype html><html><head><meta charset="utf-8"><title>テスト</title></head><body><dl><dt><a name="1">1</a> ： 作者 ： 2024/01/01 ID:abc</dt><dd>Hello<br>&gt;&gt;1</dd></dl></body></html>"#
            };
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(), body
            );
            stream
                .write_all(response.as_bytes())
                .expect("write response");
        }
    });

    let temporary = tempfile::tempdir().expect("temporary project root");
    let root = temporary.path().join("project");
    let state = AppState::default();
    project::create_project(&state, &root, "download smoke").expect("create project");
    let index = source::save_source_index(
        &state,
        source::SourceIndexInput {
            id: None,
            url: format!("http://{address}/index.html"),
            same_domain: true,
            include_url_pattern: None,
            exclude_url_pattern: None,
            include_text_pattern: None,
            exclude_text_pattern: None,
            ignore_case_text: true,
            max_links: None,
            delay_ms: 0,
        },
    )
    .expect("save source index");
    let report = tauri::async_runtime::block_on(source::download_source_index(
        &state,
        source::SourceDownloadInput {
            source_index_id: index.id,
            user_agent: Some("aa-matome-studio-test".into()),
            ingest_after_download: true,
        },
    ))
    .expect("download and ingest");
    server.join().expect("fixture server");

    assert_eq!(report.selected_links, 1);
    assert_eq!(report.fetched_html, 1);
    assert_eq!(report.ingests.len(), 1);
    assert_eq!(report.ingests[0].posts, 1);
    assert_eq!(report.ingests[0].references, 1);
    assert!(root
        .join("raw/objects")
        .read_dir()
        .expect("raw objects")
        .next()
        .is_some());

    project::close_project(&state).expect("close");
    project::open_project(&state, &root).expect("reopen");
    let documents = source::list_all_source_documents(&state).expect("documents after reopen");
    assert_eq!(documents.len(), 1);
    assert_eq!(documents[0].http_status, Some(200));
}
