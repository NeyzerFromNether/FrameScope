//! Local, manual PresentMon recording. No injection, elevation, or game launch.
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const MAX_FRAMES: usize = 2_000_000;
const MAX_CAPTURE_BYTES: usize = 32 * 1024 * 1024;
const MAX_RAW_ROW: u64 = 256 * 1024;
const MAX_RAW_ROWS: usize = 4_000_000;
const MAX_WEB_FILE: usize = 16 * 1024 * 1024;
static SESSION_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug)]
pub struct Record {
    pub number: u32,
    pub name: String,
    pub csv: PathBuf,
    pub directory: PathBuf,
    pub target: String,
    pub frame_count: usize,
    pub duration_ms: f64,
    pub skipped: usize,
}

pub struct Recording {
    child: Child,
    presentmon: PathBuf,
    session: String,
    target: String,
    number: u32,
    directory: PathBuf,
}

impl Recording {
    pub fn is_recording(&mut self) -> Result<bool, String> {
        self.child
            .try_wait()
            .map(|state| state.is_none())
            .map_err(err)
    }
    pub fn directory(&self) -> &Path {
        &self.directory
    }
    pub fn number(&self) -> u32 {
        self.number
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        // If the GUI/CLI abandons a handle, stop only our own capture. No
        // ephemeral data is marked valid by this fallback.
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = terminate_owned(self);
        }
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn timestamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}
fn record_number(path: &Path) -> Option<u32> {
    let name = path.file_name()?.to_str()?;
    let digits = name.strip_prefix("record-")?;
    if digits.len() < 4 || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let num = digits.parse::<u32>().ok()?;
    (num > 0 && name == format!("record-{num:04}")).then_some(num)
}

fn reserve_record(root: &Path) -> Result<(u32, PathBuf), String> {
    fs::create_dir_all(root).map_err(err)?;
    let mut max = 0u32;
    for item in fs::read_dir(root).map_err(err)? {
        let item = item.map_err(err)?;
        max = max.max(record_number(&item.path()).unwrap_or(0));
    }
    // create_dir is an exclusive reservation; a concurrent process can only
    // reserve a different number. Failed captures retain their raw logs.
    for _ in 0..1000 {
        max = max.checked_add(1).ok_or("Recording number exhausted.")?;
        let path = root.join(format!("record-{max:04}"));
        match fs::create_dir(&path) {
            Ok(()) => return Ok((max, path)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(err(e)),
        }
    }
    Err("Could not reserve a recording directory.".into())
}

fn valid_target(target: &str) -> bool {
    let b = target.as_bytes();
    !b.is_empty()
        && b.len() <= 255
        && !target.starts_with('-')
        && target.trim() == target
        && target.to_ascii_lowercase().ends_with(".exe")
        && target.len() > 4
        && !target.contains("..")
        && b.iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b' '))
}

fn capture_args(target: &str, output: &Path, session: &str) -> Result<Vec<OsString>, String> {
    if !valid_target(target) {
        return Err(
            "Process must be a plain executable name such as deadlock.exe, not a path.".into(),
        );
    }
    let strings = [
        "--no_console_stats",
        "--v1_metrics",
        "--no_track_input",
        "--no_track_gpu",
        "--no_track_display",
        "--process_name",
        target,
        "--session_name",
        session,
        "--output_file",
    ];
    let mut args: Vec<OsString> = strings.into_iter().map(OsString::from).collect();
    args.push(output.as_os_str().to_owned());
    Ok(args)
}

fn owned_command(exe: &Path) -> Command {
    let mut command = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW; never elevate
    }
    command.stdin(Stdio::null());
    command
}

fn new_file(path: &Path) -> Result<File, String> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(err)
}

pub fn start_record(
    presentmon: &Path,
    records_root: &Path,
    target: &str,
) -> Result<Recording, String> {
    if !valid_target(target) {
        return Err("Enter an executable basename such as deadlock.exe.".into());
    }
    let presentmon = std::path::absolute(presentmon).map_err(err)?;
    if !presentmon.is_file()
        || !presentmon
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
    {
        return Err("PresentMon executable not found.".into());
    }
    let root = std::path::absolute(records_root).map_err(err)?;
    let (number, directory) = reserve_record(&root)?;
    let session = format!(
        "FrameScope-{}-{}-{}",
        std::process::id(),
        timestamp(),
        SESSION_ID.fetch_add(1, Ordering::Relaxed)
    );
    let args = capture_args(target, &directory.join("raw.csv"), &session)?;
    let stdout = new_file(&directory.join("presentmon.stdout.log"))?;
    let stderr = new_file(&directory.join("presentmon.stderr.log"))?;
    let child = owned_command(&presentmon)
        .args(args)
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr))
        .spawn()
        .map_err(|e| format!("Could not start PresentMon: {e}"))?;
    Ok(Recording {
        child,
        presentmon,
        session,
        target: target.into(),
        number,
        directory,
    })
}

fn wait_exit(child: &mut Child, timeout: Duration) -> Result<ExitStatus, String> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(err)? {
            return Ok(status);
        }
        if start.elapsed() >= timeout {
            return Err("Process did not exit within its shutdown deadline.".into());
        }
        thread::sleep(Duration::from_millis(100));
    }
}
fn kill_owned(child: &mut Child) {
    // Child is a live process handle we created (not a pid/name search).
    let _ = child.kill();
    let _ = wait_exit(child, Duration::from_secs(3));
}
fn tail(path: &Path) -> String {
    use std::io::{Seek, SeekFrom};
    let Ok(mut f) = File::open(path) else {
        return String::new();
    };
    let Ok(meta) = f.metadata() else {
        return String::new();
    };
    let mut bom = [0u8; 2];
    let encoded = f.read_exact(&mut bom).is_ok() && (bom == [0xff, 0xfe] || bom == [0xfe, 0xff]);
    let mut start = meta.len().saturating_sub(4096);
    if encoded {
        start = start.max(2);
        // Keep the suffix on a UTF-16 code-unit boundary.
        if start % 2 != 0 {
            start += 1;
        }
    }
    if f.seek(SeekFrom::Start(start)).is_err() {
        return String::new();
    }
    let mut bytes = Vec::new();
    let _ = f.take(4096).read_to_end(&mut bytes);
    if encoded {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|p| {
                if bom == [0xff, 0xfe] {
                    u16::from_le_bytes([p[0], p[1]])
                } else {
                    u16::from_be_bytes([p[0], p[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units).trim().to_owned()
    } else {
        String::from_utf8_lossy(&bytes)
            .trim_start_matches('\u{feff}')
            .trim()
            .to_owned()
    }
}
fn diagnostics(directory: &Path) -> String {
    [
        "presentmon.stderr.log",
        "presentmon.stdout.log",
        "stop.stderr.log",
        "stop.stdout.log",
    ]
    .iter()
    .filter_map(|name| {
        let s = tail(&directory.join(name));
        (!s.is_empty()).then(|| format!("{name}: {s}"))
    })
    .collect::<Vec<_>>()
    .join("\n")
}
fn terminate_owned(rec: &mut Recording) -> Result<(), String> {
    if !rec.is_recording()? {
        return Err("PresentMon exited before Stop. This recording is incomplete.".into());
    }
    // No API accepts an arbitrary session to stop. This name was created by
    // start_record and is paired with an owned, still-running child.
    let log_file = |name: &str| {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(rec.directory.join(name))
            .map(Stdio::from)
            .unwrap_or_else(|_| Stdio::null())
    };
    let mut stopper = match owned_command(&rec.presentmon)
        .arg("--session_name")
        .arg(&rec.session)
        .arg("--terminate_existing_session")
        .stdout(log_file("stop.stdout.log"))
        .stderr(log_file("stop.stderr.log"))
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            kill_owned(&mut rec.child);
            return Err(format!("Graceful Stop could not start: {e}"));
        }
    };
    let stopped = wait_exit(&mut stopper, Duration::from_secs(20));
    if stopped.is_err() {
        kill_owned(&mut stopper);
    }
    match stopped {
        Ok(status) if status.success() => {}
        Ok(status) => {
            kill_owned(&mut rec.child);
            return Err(format!("PresentMon rejected Stop: {status}"));
        }
        Err(e) => {
            kill_owned(&mut rec.child);
            return Err(e);
        }
    }
    match wait_exit(&mut rec.child, Duration::from_secs(30)) {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("PresentMon capture exited with {status}.")),
        Err(e) => {
            kill_owned(&mut rec.child);
            Err(e)
        }
    }
}

pub fn stop_record(mut rec: Recording) -> Result<Record, String> {
    if let Err(e) = terminate_owned(&mut rec) {
        return Err(format!(
            "{e}\nIncomplete recording was not added to the library. Owned session: {}\n{}",
            rec.session,
            diagnostics(&rec.directory)
        ));
    }
    let file = File::open(rec.directory.join("raw.csv")).map_err(|e| {
        format!(
            "PresentMon did not produce a CSV ({e}). No recording saved.\n{}",
            diagnostics(&rec.directory)
        )
    })?;
    let csv = rec.directory.join("frames.csv");
    let mut out = BufWriter::new(new_file(&csv)?);
    let stats = normalize_csv(file, &mut out)
        .map_err(|e| format!("{e}\nRaw data retained locally; no valid recording saved."))?;
    out.flush().map_err(err)?;
    out.get_ref().sync_all().map_err(err)?;
    let mut meta = new_file(&rec.directory.join("record.txt"))?;
    writeln!(
        meta,
        "target={}\nframe_count={}\nduration_ms={}\nskipped={}",
        rec.target, stats.count, stats.duration_ms, stats.skipped
    )
    .map_err(err)?;
    meta.sync_all().map_err(err)?;
    let mut marker = new_file(&rec.directory.join(".complete"))?;
    marker.write_all(b"1\n").map_err(err)?;
    marker.sync_all().map_err(err)?;
    Ok(Record {
        number: rec.number,
        name: format!("Record {}", rec.number),
        csv,
        directory: rec.directory.clone(),
        target: rec.target.clone(),
        frame_count: stats.count,
        duration_ms: stats.duration_ms,
        skipped: stats.skipped,
    })
}

struct Stats {
    count: usize,
    skipped: usize,
    duration_ms: f64,
}
fn split_csv(s: &str) -> Result<Vec<String>, String> {
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut chars = s.chars().peekable();
    let mut quoted = false;
    let mut after_quote = false;
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    quoted = false;
                    after_quote = true;
                }
            } else {
                cell.push(c);
            }
        } else if c == ',' {
            row.push(cell.trim().to_owned());
            cell.clear();
            after_quote = false;
            if row.len() >= 256 {
                return Err("Too many CSV fields.".into());
            }
        } else if c == '"' {
            if after_quote || !cell.trim().is_empty() {
                return Err("Invalid CSV quoting.".into());
            }
            cell.clear();
            quoted = true;
        } else if after_quote && !c.is_whitespace() {
            return Err("Invalid CSV quoting.".into());
        } else {
            cell.push(c);
        }
    }
    if quoted {
        return Err("Unclosed CSV quote.".into());
    }
    row.push(cell.trim().to_owned());
    Ok(row)
}
fn key(s: &str) -> String {
    s.to_ascii_lowercase()
        .chars()
        .filter(|c| {
            !c.is_whitespace()
                && *c != '_'
                && *c != '-'
                && *c != '('
                && *c != ')'
                && *c != '['
                && *c != ']'
        })
        .collect()
}
fn read_raw_row(reader: &mut impl BufRead, line: &mut Vec<u8>) -> Result<bool, String> {
    line.clear();
    let bytes = reader
        .take(MAX_RAW_ROW + 1)
        .read_until(b'\n', line)
        .map_err(err)?;
    if bytes as u64 > MAX_RAW_ROW {
        return Err("PresentMon CSV contains an excessively long line.".into());
    }
    Ok(bytes != 0)
}
fn normalize_csv(input: impl Read, mut output: impl Write) -> Result<Stats, String> {
    let mut reader = BufReader::new(input);
    let mut line = Vec::new();
    if !read_raw_row(&mut reader, &mut line)? {
        return Err("Capture is empty. Play the game while recording.".into());
    }
    let header = std::str::from_utf8(&line)
        .map_err(err)?
        .trim_start_matches('\u{feff}')
        .trim_end_matches(['\r', '\n']);
    let columns = split_csv(header)?;
    let keys: Vec<_> = columns.iter().map(|s| key(s)).collect();
    let valid_columns: Vec<_> = keys
        .iter()
        .enumerate()
        .filter(|(_, name)| {
            matches!(
                name.as_str(),
                "msbetweenpresents" | "frametime" | "frametimems"
            )
        })
        .map(|(i, _)| i)
        .collect();
    if valid_columns.len() != 1 {
        return Err(
            "Expected exactly one MsBetweenPresents or FrameTimeMs column in PresentMon CSV."
                .into(),
        );
    }
    let duration_index = valid_columns[0];
    let ids: Vec<_> = keys
        .iter()
        .enumerate()
        .filter_map(|(i, k)| match k.as_str() {
            "application" => Some((i, 0)),
            "processid" | "pid" => Some((i, 1)),
            "swapchain" | "swapchainaddress" => Some((i, 2)),
            _ => None,
        })
        .collect();
    let mut identities: [Option<String>; 3] = [None, None, None];
    let mut stats = Stats {
        count: 0,
        skipped: 0,
        duration_ms: 0.0,
    };
    output.write_all(b"FrameTimeMs\n").map_err(err)?;
    let mut written = 12usize;
    let mut rows = 0usize;
    while read_raw_row(&mut reader, &mut line)? {
        let s = std::str::from_utf8(&line)
            .map_err(err)?
            .trim_end_matches(['\r', '\n']);
        if s.trim().is_empty() {
            continue;
        }
        rows += 1;
        if rows > MAX_RAW_ROWS {
            return Err("Raw capture row limit exceeded. Use shorter recordings.".into());
        }
        let row = split_csv(s)?;
        if row.len() != columns.len() {
            stats.skipped += 1;
            continue;
        }
        let ms = row[duration_index].parse::<f64>().unwrap_or(f64::NAN);
        let rounded = (ms * 1e6).round() / 1e6;
        if !rounded.is_finite() || rounded <= 0.0 {
            stats.skipped += 1;
            continue;
        }
        for &(i, kind) in &ids {
            let v = &row[i];
            if v.is_empty() {
                continue;
            }
            if let Some(previous) = &identities[kind] {
                if previous != v {
                    return Err("Capture contains multiple applications, ProcessIDs or SwapChainAddresses. Filter to one process and swapchain before comparison; streams were not merged.".into());
                }
            } else {
                identities[kind] = Some(v.clone());
            }
        }
        if stats.count >= MAX_FRAMES {
            return Err(
                "Capture exceeds 2,000,000 valid frames. Use shorter recordings; raw CSV retained."
                    .into(),
            );
        }
        let ms_text = format!("{rounded:.6}");
        let compact = ms_text.trim_end_matches('0').trim_end_matches('.');
        written = written
            .checked_add(compact.len() + 1)
            .ok_or("CSV size overflow.")?;
        if written > MAX_CAPTURE_BYTES {
            return Err("Compact capture exceeds 32 MiB. Use shorter recordings.".into());
        }
        writeln!(output, "{compact}").map_err(err)?;
        stats.count += 1;
        stats.duration_ms += rounded;
        if !stats.duration_ms.is_finite() {
            return Err("Invalid capture duration.".into());
        }
    }
    if stats.count == 0 {
        return Err(
            "No valid frames captured. Start recording, then play the chosen game before Stop."
                .into(),
        );
    }
    output.flush().map_err(err)?;
    Ok(stats)
}

pub fn list_records(root: &Path) -> Result<Vec<Record>, String> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut output = Vec::new();
    for entry in fs::read_dir(root).map_err(err)? {
        let p = entry.map_err(err)?.path();
        let Some(number) = record_number(&p) else {
            continue;
        };
        if !read_bounded(&p.join(".complete"), 8)
            .ok()
            .is_some_and(|b| b == b"1" || b == b"1\n")
        {
            continue;
        }
        let csv = p.join("frames.csv");
        let Ok(meta) = read_bounded(&p.join("record.txt"), 4096)
            .and_then(|b| String::from_utf8(b).map_err(err))
        else {
            continue;
        };
        if !csv.is_file() {
            continue;
        }
        let fields = |name: &str| {
            meta.lines().find_map(|line| {
                line.split_once('=')
                    .filter(|(k, _)| *k == name)
                    .map(|(_, v)| v)
            })
        };
        let target = fields("target").unwrap_or("");
        let frame_count = fields("frame_count")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let duration_ms = fields("duration_ms")
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0);
        let skipped = fields("skipped")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let bytes = csv.metadata().map(|m| m.len()).unwrap_or(0);
        if !valid_target(target)
            || frame_count == 0
            || frame_count > MAX_FRAMES
            || !duration_ms.is_finite()
            || duration_ms <= 0.0
            || bytes <= 12
            || bytes > MAX_CAPTURE_BYTES as u64
        {
            continue;
        }
        output.push(Record {
            number,
            name: format!("Record {number}"),
            csv,
            directory: p,
            target: target.to_owned(),
            frame_count,
            duration_ms,
            skipped,
        });
    }
    output.sort_by_key(|r| r.number);
    Ok(output)
}

fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let mut f = File::open(path).map_err(err)?.take(limit as u64 + 1);
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).map_err(err)?;
    if bytes.len() > limit {
        return Err(format!("File exceeds {} MiB limit.", limit / (1024 * 1024)));
    }
    Ok(bytes)
}
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = ((chunk[0] as u32) << 16)
            | ((chunk.get(1).copied().unwrap_or(0) as u32) << 8)
            | chunk.get(2).copied().unwrap_or(0) as u32;
        output.push(ALPHABET[((n >> 18) & 63) as usize] as char);
        output.push(ALPHABET[((n >> 12) & 63) as usize] as char);
        output.push(if chunk.len() > 1 {
            ALPHABET[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        output.push(if chunk.len() > 2 {
            ALPHABET[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    output
}
fn report_name(path: &Path, fallback: &str) -> String {
    if let Some(num) = path.parent().and_then(record_number) {
        format!("Record {num}")
    } else {
        fallback.to_owned()
    }
}
pub fn render_report(a: &Path, b: &Path, web: &Path, output: &Path) -> Result<PathBuf, String> {
    let a_data = read_bounded(a, MAX_CAPTURE_BYTES)?;
    let b_data = read_bounded(b, MAX_CAPTURE_BYTES)?;
    for bytes in [&a_data, &b_data] {
        if std::str::from_utf8(bytes).map_err(err)?.trim().is_empty() {
            return Err("Report input CSV is empty.".into());
        }
    }
    let a_name = report_name(a, "Capture A");
    let b_name = report_name(b, "Capture B");
    let html =
        String::from_utf8(read_bounded(&web.join("index.html"), MAX_WEB_FILE)?).map_err(err)?;
    let anchor = "<script defer src=\"app.js\"></script>";
    if html.matches(anchor).count() != 1 {
        return Err("Could not find unique app.js script in web viewer.".into());
    }
    let html = html.replacen(
        anchor,
        &format!("<script defer src=\"capture-data.js\"></script>\n  {anchor}"),
        1,
    );
    let files = ["styles.css", "core.js", "app.js"]
        .into_iter()
        .map(|name| read_bounded(&web.join(name), MAX_WEB_FILE).map(|v| (name, v)))
        .collect::<Result<Vec<_>, _>>()?;
    // The destination is exclusively created; no existing report is overwritten.
    fs::create_dir(output).map_err(|e| format!("Report output must be a new directory: {e}"))?;
    for (name, data) in files {
        new_file(&output.join(name))?
            .write_all(&data)
            .map_err(err)?;
    }
    let mut data = BufWriter::new(new_file(&output.join("capture-data.js"))?);
    // Names are constants or numeric Record labels, CSV bytes only base64;
    // no source path is interpolated into executable JavaScript.
    write!(data,"globalThis.FRAMESCOPE_CAPTURE = {{a:{{name:'{a_name}',base64:'{}'}},b:{{name:'{b_name}',base64:'{}'}}}};\n",base64(&a_data),base64(&b_data)).map_err(err)?;
    data.flush().map_err(err)?;
    let index = output.join("index.html");
    new_file(&index)?.write_all(html.as_bytes()).map_err(err)?;
    Ok(index)
}

/// Open an existing report using the OS file association, not a shell command.
#[cfg(windows)]
pub fn open_report(path: &Path) -> Result<(), String> {
    use std::{ffi::c_void, os::windows::ffi::OsStrExt, ptr};
    #[link(name = "Shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut c_void,
            op: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }
    let path = std::path::absolute(path).map_err(err)?;
    if !path.is_file() {
        return Err("Report file not found.".into());
    }
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err("Invalid report path.".into());
    }
    wide.push(0);
    let open: Vec<u16> = "open\0".encode_utf16().collect();
    // SAFETY: strings are NUL-terminated and valid for this synchronous call;
    // no parameters or shell command line are used.
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            open.as_ptr(),
            wide.as_ptr(),
            ptr::null(),
            ptr::null(),
            1,
        )
    };
    if result <= 32 {
        Err(format!("Windows could not open report (code {result})."))
    } else {
        Ok(())
    }
}
#[cfg(not(windows))]
pub fn open_report(_: &Path) -> Result<(), String> {
    Err("Open is supported on Windows; open index.html in your browser.".into())
}

#[cfg(test)]
#[path = "../tests/unit/core.rs"]
mod tests;
