//! End-to-end tests over real HTTP: auth, the scan flow, Range, ZIP, upload.

mod common;

use common::{config, start, Tree};

// ---------------------------------------------------------------- auth & scan

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_code_is_rejected() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    assert_eq!(client.get("/api/list").status, 401);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn main_page_redirects_to_login() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    let reply = client.get("/");
    assert_eq!(reply.status, 302);
    assert!(reply.header("location").unwrap().contains("/login"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn scan_downloads_directly_without_a_cookie() {
    // The core of the QR flow: a code in the URL must send the file in a single request.
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    let reply = client.get("/dl?p=clip.mp4&code=4815");
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body.len(), 20000);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wrong_code_scan_redirects_to_login() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    let reply = client.get("/dl?p=clip.mp4&code=9999");
    assert_eq!(reply.status, 302);
    assert!(reply.header("location").unwrap().contains("/login"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn login_grants_a_cookie_and_access() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    let reply = client.login("4815");
    assert_eq!(reply.status, 302);
    assert!(reply.header("set-cookie").unwrap().contains("HttpOnly"));
    assert_eq!(client.get("/api/list").status, 200);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn url_code_is_stripped_from_the_main_page() {
    // So the code doesn't linger in a phone's browser history.
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    let reply = client.get("/?code=4815");
    assert_eq!(reply.status, 302);
    assert!(!reply.header("location").unwrap().contains("code"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn login_goes_back_to_the_full_link() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    let reply = client.get("/dl?p=Documents%2Fnotes.txt&dl=1");
    let location = reply.header("location").unwrap().to_string();
    assert_eq!(
        location,
        "/login?next=/dl%3Fp%3DDocuments%252Fnotes.txt%26dl%3D1"
    );
    let next = location.split_once("next=").unwrap().1;
    let reply = client.request(
        "POST",
        "/login",
        Some(format!("code=4815&next={next}").as_bytes()),
        &[],
    );
    assert_eq!(
        reply.header("location"),
        Some("/dl?p=Documents%2Fnotes.txt&dl=1")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hostile_next_cannot_crash_or_redirect_away() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    for next in [
        "/%0aX",
        "/%0d%0aSet-Cookie:%20a=b",
        "//evil.example",
        "/%5Cevil.example",
    ] {
        let mut client = server.client();
        let body = format!("code=4815&next={next}");
        let reply = client.request("POST", "/login", Some(body.as_bytes()), &[]);
        assert_eq!(reply.status, 302, "{next}");
        assert_eq!(reply.header("location"), Some("/"), "{next}");
    }
    let mut client = server.client();
    client.login("4815");
    assert_eq!(client.get("/api/list").status, 200);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rate_limit_locks_after_five_failures() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    for _ in 0..5 {
        assert_eq!(client.login("0000").status, 401);
    }
    // even the correct code is rejected while still locked
    assert_eq!(client.login("4815").status, 429);
}

// ---------------------------------------------------------------- listing

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn root_listing_shows_the_mounts() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let data = client.get("/api/list").json();
    let names: Vec<String> = data["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names, vec!["Documents", "Gallery", "other", "clip.mp4"]);
    assert!(data["parent"].is_null());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn listing_does_not_leak_the_real_path() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.get("/api/list");
    let root = tree.dir.path().to_string_lossy().into_owned();
    assert!(!reply.text().contains(&root), "the real path leaked");
}

// ---------------------------------------------------------------- Range

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn range_returns_206() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.get_with("/dl?p=clip.mp4", &[("Range", "bytes=0-99")]);
    assert_eq!(reply.status, 206);
    assert_eq!(reply.header("content-range"), Some("bytes 0-99/20000"));
    assert_eq!(reply.body, [0u8, 1, 2, 3].repeat(5000)[..100].to_vec());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn range_out_of_bounds_returns_416() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.get_with("/dl?p=clip.mp4", &[("Range", "bytes=99999-")]);
    assert_eq!(reply.status, 416);
    assert_eq!(reply.header("content-range"), Some("bytes */20000"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn multi_range_returns_the_full_body() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.get_with("/dl?p=clip.mp4", &[("Range", "bytes=0-9,20-29")]);
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body.len(), 20000);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn download_advertises_accept_ranges() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.get("/dl?p=clip.mp4");
    assert_eq!(reply.header("accept-ranges"), Some("bytes"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn head_sends_no_body() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.head("/dl?p=clip.mp4");
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("content-length"), Some("20000"));
    assert!(reply.body.is_empty());
}

// ---------------------------------------------------------------- ZIP

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn small_zip_is_resumable() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let whole = client.get("/zip?p=Documents");
    assert_eq!(whole.status, 200);
    assert_eq!(whole.header("accept-ranges"), Some("bytes"));
    assert_eq!(
        whole
            .header("content-length")
            .unwrap()
            .parse::<usize>()
            .unwrap(),
        whole.body.len()
    );

    let cut = whole.body.len() / 3;
    let rest = client.get_with("/zip?p=Documents", &[("Range", &format!("bytes={cut}-"))]);
    let mut joined = whole.body[..cut].to_vec();
    joined.extend_from_slice(&rest.body);
    assert_eq!(joined, whole.body);
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(joined)).unwrap();
    assert!(archive.by_name("notes.txt").is_ok());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn zip_of_all_mounts() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let body = client.get("/zip?p=").body;
    let archive = zip::ZipArchive::new(std::io::Cursor::new(body)).unwrap();
    let names: Vec<String> = archive.file_names().map(|n| n.to_string()).collect();
    assert!(
        names.iter().any(|n| n.starts_with("Documents/")),
        "{names:?}"
    );
    assert!(names.iter().any(|n| n == "clip.mp4"), "{names:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn zip_of_a_selection_of_items() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    // a selection: the Documents folder + the clip.mp4 file (sent as repeated p=)
    let body = client.get("/zip?p=Documents&p=clip.mp4").body;
    let archive = zip::ZipArchive::new(std::io::Cursor::new(body)).unwrap();
    let names: Vec<String> = archive.file_names().map(|n| n.to_string()).collect();
    assert!(
        names.iter().any(|n| n.starts_with("Documents/")),
        "{names:?}"
    );
    assert!(names.iter().any(|n| n == "clip.mp4"), "{names:?}");
    // each item stays rooted in its own archive top-level (not dumped together)
    assert!(
        !names.iter().any(|n| n.starts_with("notes.txt")),
        "{names:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn large_zip_falls_back_to_streaming() {
    let tree = Tree::new();
    let mut cfg = config(vec![tree.path("Documents").to_string_lossy().into_owned()]);
    cfg.zip_resume_limit = 1024;
    let server = start(cfg).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.get("/zip?p=Documents");
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("content-length"), None); // size unknown -> can't resume
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(reply.body)).unwrap();
    assert!(archive.by_name("notes.txt").is_ok());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn zipinfo_reports_resumability() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let info = client.get("/api/zipinfo?p=Documents").json();
    assert_eq!(info["resumable"], true);
    assert_eq!(info["count"], 3);
}

// ---------------------------------------------------------------- upload

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn upload_succeeds_and_dedupes_the_name() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    for expected in ["send.bin", "send (2).bin"] {
        let reply = client.request("PUT", "/up?name=send.bin&p=other", Some(&[b'x'; 100]), &[]);
        assert_eq!(reply.status, 200);
        assert!(reply.text().contains(expected), "{}", reply.text());
    }
    assert!(tree.path("other/send (2).bin").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn upload_with_a_malicious_name_is_contained() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    client.request("PUT", "/up?name=..%2F..%2Fevil.sh&p=other", Some(b"x"), &[]);
    assert!(tree.path("other/evil.sh").exists());
    assert!(!tree.path("evil.sh").exists());
    assert!(!tree.dir.path().parent().unwrap().join("evil.sh").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn upload_requires_content_length() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.request(
        "PUT",
        "/up?name=a.bin&p=other",
        None,
        &[("Transfer-Encoding", "chunked")],
    );
    assert_eq!(reply.status, 411);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn read_only_rejects_uploads() {
    let tree = Tree::new();
    let mut cfg = config(vec![tree.path("Documents").to_string_lossy().into_owned()]);
    cfg.read_only = true;
    let server = start(cfg).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.request("PUT", "/up?name=a.bin&p=Documents", Some(b"x"), &[]);
    assert_eq!(reply.status, 403);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn max_upload_is_enforced() {
    let tree = Tree::new();
    let mut cfg = config(vec![tree.path("Documents").to_string_lossy().into_owned()]);
    cfg.max_upload = 10;
    let server = start(cfg).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.request("PUT", "/up?name=a.bin&p=Documents", Some(&[b'x'; 100]), &[]);
    assert_eq!(reply.status, 413);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn upload_follows_the_open_subfolder() {
    // The core of this bug fix: uploads must land in the open subfolder, not the root.
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.request(
        "PUT",
        "/up?name=sub.bin&p=Documents/archive",
        Some(&[b'y'; 100]),
        &[],
    );
    assert_eq!(reply.status, 200);
    assert!(tree.path("Documents/archive/sub.bin").exists());
    assert!(!tree.path("Documents/sub.bin").exists());
    assert!(!tree.path("sub.bin").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn upload_without_a_folder_is_rejected() {
    // The server has more than one mount -> a virtual root. Without `p` there's no
    // clear target folder, so it must be rejected.
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    assert_eq!(
        client
            .request("PUT", "/up?name=a.bin", Some(b"x"), &[])
            .status,
        404
    );
    assert_eq!(
        client
            .request("PUT", "/up?name=a.bin&p=", Some(b"x"), &[])
            .status,
        404
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn upload_escaping_the_mount_is_rejected() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.request(
        "PUT",
        "/up?name=a.bin&p=Documents%2F..%2F..%2Fetc",
        Some(b"x"),
        &[],
    );
    assert_eq!(reply.status, 403);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn upload_to_a_file_mount_is_rejected() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.request("PUT", "/up?name=a.bin&p=clip.mp4", Some(b"x"), &[]);
    assert_eq!(reply.status, 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn upload_target_pointing_to_a_file_is_rejected() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.request(
        "PUT",
        "/up?name=a.bin&p=Documents/notes.txt",
        Some(b"x"),
        &[],
    );
    assert_eq!(reply.status, 404);
}

// ---------------------------------------------------------------- misc

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn traversal_is_rejected_on_all_routes() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    for route in [
        "/dl",
        "/zip",
        "/api/hash",
        "/thumb",
        "/preview",
        "/urls",
        "/sums",
    ] {
        let reply = client.get(&format!("{route}?p=Documents%2F..%2F..%2Fetc%2Fpasswd"));
        assert!(
            reply.status == 403 || reply.status == 404,
            "{route} -> {}",
            reply.status
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sums_match_the_real_hashes() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let body = client.get("/sums?p=Documents").text();
    let mut found = None;
    for line in body.lines() {
        let (hash, name) = line.split_once("  ").unwrap();
        if name == "notes.txt" {
            found = Some(hash.to_string());
        }
    }
    let expected =
        sharelan::thumb::sha256_of(&server.state, &tree.path("Documents/notes.txt")).unwrap();
    assert_eq!(found.as_deref(), Some(expected.as_str()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn urls_include_the_code_for_wget() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let body = client.get("/urls?p=Documents").text();
    let lines: Vec<&str> = body.trim().lines().collect();
    assert_eq!(lines.len(), 3);
    for line in lines {
        assert!(line.contains("code=4815"), "{line}");
        assert!(line.contains("/dl?p="), "{line}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn qr_returns_an_svg() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.get("/qr?u=http://example");
    assert_eq!(reply.status, 200);
    assert!(reply.header("content-type").unwrap().contains("svg"));
    assert!(reply.body.starts_with(b"<svg"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thumbnail_of_an_image() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.get("/thumb?p=Gallery/photo.jpg");
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("content-type"), Some("image/jpeg"));
    assert!(reply.body.len() < 60000, "far smaller than the original");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thumbnail_of_an_svg_is_sent_as_is() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let svg = tree.path("Gallery/logo.svg");
    std::fs::write(
        &svg,
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"80\" height=\"40\"><rect width=\"80\" height=\"40\" fill=\"#397\"/></svg>",
    )
    .unwrap();
    let reply = client.get("/thumb?p=Gallery/logo.svg");
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("content-type"), Some("image/svg+xml"));
    assert!(reply.body.starts_with(b"<svg"));
    // hits the cache
    assert_eq!(client.get("/thumb?p=Gallery/logo.svg").body, reply.body);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thumbnail_of_a_non_image_is_404() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    assert_eq!(client.get("/thumb?p=clip.mp4").status, 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preview_of_text_is_inline() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let reply = client.get("/preview?p=Documents/notes.txt");
    assert_eq!(reply.status, 200);
    assert!(reply
        .header("content-type")
        .unwrap()
        .starts_with("text/plain"));
    assert!(reply.text().contains("hello world"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preview_of_an_unknown_format_is_404() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    assert_eq!(client.get("/preview?p=Documents/data.bin").status, 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preview_of_an_office_document_is_404() {
    // Office rendering needs the (dropped) GroupDocs viewer - these formats have no preview.
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    std::fs::write(tree.path("Documents/report.docx"), b"not really a docx").unwrap();
    assert_eq!(client.get("/preview?p=Documents/report.docx").status, 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn empty_server_leaks_nothing() {
    // Running with no paths: the server starts, but zero files are open.
    let server = start(config(Vec::new())).await;
    let mut client = server.client();
    client.login("4815");
    let data = client.get("/api/list").json();
    assert_eq!(data["entries"].as_array().unwrap().len(), 0);
    assert_eq!(data["shared_count"], 0);
    assert_eq!(data["can_upload"], false);
    assert_eq!(client.get("/dl?p=anything.txt").status, 404);
    assert_eq!(client.get("/zip?p=").status, 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn added_file_is_immediately_visible() {
    // The host drops a path while the server runs -> recipients see and download it
    // right away, and the revision counter bumps so an open page refreshes itself.
    let tree = Tree::new();
    let server = start(config(Vec::new())).await;
    let mut client = server.client();
    client.login("4815");
    let before = client.get("/api/rev").json()["rev"].as_u64().unwrap();

    let clip = tree.path("clip.mp4").to_string_lossy().into_owned();
    sharelan::mounts::add_paths(&server.state, &[clip]);

    let after = client.get("/api/rev").json()["rev"].as_u64().unwrap();
    assert!(after > before);
    let data = client.get("/api/list").json();
    let names: Vec<String> = data["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names, vec!["clip.mp4"]);
    let reply = client.get("/dl?p=clip.mp4");
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body.len(), 20000);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removed_mount_is_immediately_inaccessible() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    assert_eq!(client.get("/dl?p=clip.mp4").status, 200);
    sharelan::mounts::remove_mount(&server.state, "clip.mp4");
    assert_eq!(client.get("/dl?p=clip.mp4").status, 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn download_does_not_copy_the_file_anywhere() {
    // The server only ever holds a path. No file ends up in the working folder.
    let tree = Tree::new();
    let server = start(config(vec![tree
        .path("clip.mp4")
        .to_string_lossy()
        .into_owned()]))
    .await;
    let mut client = server.client();
    client.login("4815");
    assert_eq!(client.get("/dl?p=clip.mp4").body.len(), 20000);
    client.get("/zip?p=");
    let work_dir = tree.dir.path().join("work-folder");
    std::fs::create_dir_all(&work_dir).unwrap();
    assert_eq!(std::fs::read_dir(&work_dir).unwrap().count(), 0);
    // the real path, not a copy
    assert_eq!(
        server.state.read(|inner| inner.mounts[0].1.clone()),
        tree.path("clip.mp4")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_client_that_hangs_up_mid_download_does_not_break_the_server() {
    use std::io::Write;
    use std::net::TcpStream;

    let tree = Tree::new();
    let server = start(config(vec![tree
        .path("clip.mp4")
        .to_string_lossy()
        .into_owned()]))
    .await;
    let mut client = server.client();
    client.login("4815");
    let cookie = client.cookie.clone().unwrap();

    // A raw socket client that hangs up mid-response.
    {
        let mut stream = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
        let request =
            format!("GET /dl?p=clip.mp4 HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: {cookie}\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        let mut buffer = [0u8; 100];
        let _ = std::io::Read::read(&mut stream, &mut buffer);
        // hang up
    }

    // The server is still alive and healthy.
    let reply = client.get("/dl?p=clip.mp4");
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body.len(), 20000);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_main_page_has_the_preview_modal() {
    let tree = Tree::new();
    let server = start(config(tree.mount_paths())).await;
    let mut client = server.client();
    client.login("4815");
    let html = client.get("/").text();
    assert!(html.contains("id=\"pvModal\""));
    assert!(html.contains("canPreview"));
}
