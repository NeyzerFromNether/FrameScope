use super::*;
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static TEST_ID: AtomicU64 = AtomicU64::new(0);
struct TestDir(PathBuf);
impl TestDir {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "framescope-test-{}-{}-{}",
            std::process::id(),
            timestamp(),
            TEST_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn manual_capture_args_never_add_time_or_elevation() {
    let a = capture_args(
        "deadlock.exe",
        Path::new("C:/test dir/raw.csv"),
        "FrameScope-test",
    )
    .unwrap();
    let a: Vec<_> = a.iter().map(|x| x.to_string_lossy()).collect();
    for req in [
        "--process_name",
        "deadlock.exe",
        "--output_file",
        "C:/test dir/raw.csv",
        "--session_name",
        "FrameScope-test",
        "--no_console_stats",
        "--v1_metrics",
        "--no_track_input",
        "--no_track_gpu",
        "--no_track_display",
    ] {
        assert!(a.iter().any(|x| x == req), "{req} missing");
    }
    for forbidden in [
        "--timed",
        "--terminate_after_timed",
        "--terminate_on_proc_exit",
        "--restart_as_admin",
        "--stop_existing_session",
        "--terminate_existing_session",
    ] {
        assert!(!a.iter().any(|x| x == forbidden), "{forbidden} present");
    }
}

#[test]
fn invalid_target_is_rejected() {
    for s in [
        "",
        "not-exe",
        "-x.exe",
        "../game.exe",
        "C:\\game.exe",
        "a.exe\n",
        "a/b.exe",
    ] {
        assert!(capture_args(s, Path::new("raw.csv"), "x").is_err(), "{s:?}");
    }
}

#[test]
fn normalize_valid_presentmon_rows_and_skip_zero_or_invalid() {
    let input=b"\xef\xbb\xbfApplication,ProcessID,SwapChainAddress,MsBetweenPresents\r\n\"game, test.exe\",60,0xa,0\r\n\"game, test.exe\",60,0xa,16.666667\r\n\"game, test.exe\",60,0xa,20.0\r\nother.exe,70,0xb,NaN\r\n";
    let mut out = Vec::new();
    let stats = normalize_csv(Cursor::new(input), &mut out).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "FrameTimeMs\n16.666667\n20\n"
    );
    assert_eq!(stats.count, 2);
    assert_eq!(stats.skipped, 2);
    assert!((stats.duration_ms - 36.666667).abs() < 1e-8);
}

#[test]
fn rejects_mixed_valid_streams_and_missing_columns() {
    for input in [
       "Application,ProcessID,SwapChainAddress,MsBetweenPresents\ngame.exe,1,0x1,16\ngame.exe,1,0x2,16\n",
       "ProcessID,MsBetweenPresents\n1,16\n2,17",
       "Application,MsBetweenPresents\na.exe,16\nb.exe,17",
       "FPS\n60",
       "MsBetweenPresents\n0\nNaN",
       "MsBetweenPresents,MsBetweenPresents\n16,17"
    ] {assert!(normalize_csv(Cursor::new(input.as_bytes()),Vec::new()).is_err(),"{input}");}
}

#[test]
fn ignores_empty_identifiers_but_remembers_known_one() {
    let x = b"ProcessID,MsBetweenPresents\n1,16\n,17\n2,18";
    assert!(normalize_csv(Cursor::new(x), Vec::new()).is_err());
    let x = b"ProcessID,MsBetweenPresents\n1,16\n,17\n1,18";
    assert_eq!(normalize_csv(Cursor::new(x), Vec::new()).unwrap().count, 3);
}

#[test]
fn number_reservation_preserves_existing_and_skips_failed_records() {
    let t = TestDir::new();
    let (a, ap) = reserve_record(t.path()).unwrap();
    let (b, bp) = reserve_record(t.path()).unwrap();
    let (c, _) = reserve_record(t.path()).unwrap();
    assert_eq!((a, b, c), (1, 2, 3));
    fs::write(ap.join("frames.csv"), "FrameTimeMs\n16\n").unwrap();
    fs::write(
        ap.join("record.txt"),
        "target=game.exe\nframe_count=1\nduration_ms=16\nskipped=0\n",
    )
    .unwrap();
    fs::write(ap.join(".complete"), b"1").unwrap();
    fs::write(bp.join("frames.csv"), "FrameTimeMs\n17\n").unwrap();
    let records = list_records(t.path()).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].number, 1);
    assert_eq!(records[0].name, "Record 1");
}

#[test]
fn report_copies_web_files_and_injects_safe_base64_data_before_app() {
    let t = TestDir::new();
    let w = t.path().join("web");
    fs::create_dir(&w).unwrap();
    fs::write(
        w.join("index.html"),
        "<script defer src=\"core.js\"></script>\n<script defer src=\"app.js\"></script>",
    )
    .unwrap();
    for f in ["styles.css", "core.js", "app.js"] {
        fs::write(w.join(f), f).unwrap();
    }
    let a = t.path().join("record-0001");
    fs::create_dir(&a).unwrap();
    let a = a.join("frames.csv");
    fs::write(&a, "FrameTimeMs\n16\n").unwrap();
    let b = t.path().join("record-0002");
    fs::create_dir(&b).unwrap();
    let b = b.join("frames.csv");
    fs::write(&b, "FrameTimeMs\n8\n").unwrap();
    let out = t.path().join("report");
    let index = render_report(&a, &b, &w, &out).unwrap();
    let s = fs::read_to_string(index).unwrap();
    assert!(s.find("capture-data.js").unwrap() < s.find("app.js").unwrap());
    let data = fs::read_to_string(out.join("capture-data.js")).unwrap();
    assert!(data.contains("Record 1"));
    assert!(data.contains("Record 2"));
    assert!(data.contains("RnJhbWVUaW1lTXMKMTYK"));
    assert!(data.contains("RnJhbWVUaW1lTXMKOCg=") == false);
    assert!(data.contains("RnJhbWVUaW1lTXMK OAo=".replace(" ", "").as_str()));
    assert!(!data.contains(&t.path().to_string_lossy().to_string()));
    assert!(render_report(&a, &b, &w, &out).is_err());
}

#[test]
fn base64_padding_is_standard() {
    for (x, y) in [
        (b"".as_slice(), ""),
        (b"f", "Zg=="),
        (b"fo", "Zm8="),
        (b"foo", "Zm9v"),
        (b"foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(base64(x), y);
    }
}

#[test]
fn incomplete_completion_marker_never_lists_record() {
    let t = TestDir::new();
    let (_, p) = reserve_record(t.path()).unwrap();
    fs::write(p.join("frames.csv"), "FrameTimeMs\n16\n").unwrap();
    fs::write(
        p.join("record.txt"),
        "target=game.exe\nframe_count=1\nduration_ms=16\nskipped=0\n",
    )
    .unwrap();
    fs::write(p.join(".complete"), b"").unwrap();
    assert!(list_records(t.path()).unwrap().is_empty());
}

#[test]
fn row_limit_never_silently_truncates() {
    let mut s = String::from("MsBetweenPresents\n");
    s.push_str(&"1\n".repeat(MAX_FRAMES + 1));
    let err = normalize_csv(Cursor::new(s.as_bytes()), std::io::sink())
        .err()
        .unwrap();
    assert!(err.contains("2,000,000"));
}

#[test]
fn diagnostics_tail_decodes_utf16_bom_and_keeps_bounded_suffix() {
    let dir = TestDir::new();
    for little in [true, false] {
        let path = dir.path().join(if little { "le.log" } else { "be.log" });
        let mut bytes = if little {
            vec![0xff, 0xfe]
        } else {
            vec![0xfe, 0xff]
        };
        for c in ("Ignored message. ".repeat(600) + "Session failed: access denied.").encode_utf16()
        {
            bytes.extend_from_slice(&if little {
                c.to_le_bytes()
            } else {
                c.to_be_bytes()
            });
        }
        fs::write(&path, bytes).unwrap();
        let msg = tail(&path);
        assert!(msg.ends_with("Session failed: access denied."), "{msg}");
        assert!(!msg.contains('\0'));
        assert!(msg.len() < 4096);
    }
    let path = dir.path().join("utf8.log");
    fs::write(&path, "collector denied access").unwrap();
    assert_eq!(tail(&path), "collector denied access");
}
