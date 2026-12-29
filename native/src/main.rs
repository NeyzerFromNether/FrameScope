use framescope_core::{list_records, open_report, render_report, start_record, stop_record};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    io::{self, Write},
    path::PathBuf,
    sync::mpsc,
    thread,
    time::Duration,
};
fn usage() {
    println!(
        "FrameScope 0.2
Usage:
  framescope-core record --presentmon <exe> [--process <game.exe>] --records <dir>
     Starts a manual recording. Play normally, then press Enter to Stop.
  framescope-core list --records <dir>
  framescope-core report --a <csv> --b <csv> --web-dir <root> --output <new directory> [--open]"
    );
}
fn parse(
    args: Vec<OsString>,
    allowed: &[&str],
    open: bool,
) -> Result<(BTreeMap<String, OsString>, bool), String> {
    let mut opts = BTreeMap::new();
    let mut flag = false;
    let mut itr = args.into_iter();
    while let Some(raw) = itr.next() {
        let key = raw.into_string().map_err(|_| "Invalid option name.")?;
        if key == "--open" && open && !flag {
            flag = true;
            continue;
        }
        if !allowed.contains(&key.as_str()) || opts.contains_key(&key) {
            return Err(format!("Unknown or duplicate option: {key}"));
        }
        let value = itr
            .next()
            .ok_or_else(|| format!("Missing value for {key}"))?;
        if value.is_empty() {
            return Err(format!("Empty value for {key}"));
        }
        opts.insert(key, value);
    }
    Ok((opts, flag))
}
fn path(opts: &BTreeMap<String, OsString>, k: &str) -> Result<PathBuf, String> {
    opts.get(k)
        .map(PathBuf::from)
        .ok_or_else(|| format!("Missing {k}"))
}
fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let cmd = args
        .next()
        .and_then(|s| s.into_string().ok())
        .unwrap_or_default();
    let remaining = args.collect::<Vec<_>>();
    match cmd.as_str() {
        "" | "--help" | "-h" => {
            usage();
            Ok(())
        }
        "record" => {
            let (opts, _) = parse(
                remaining,
                &["--presentmon", "--process", "--records"],
                false,
            )?;
            let target = match opts.get("--process") {
                Some(s) => s.to_str().ok_or("Invalid process name.")?,
                None => "deadlock.exe",
            };
            let mut recording = start_record(
                &path(&opts, "--presentmon")?,
                &path(&opts, "--records")?,
                target,
            )?;
            println!(
                "RECORDING Record {}. Play normally. Press Enter to stop.",
                recording.number()
            );
            io::stdout().flush().map_err(|e| e.to_string())?;
            let (tx, rx) = mpsc::channel();
            thread::spawn(move || {
                let mut line = String::new();
                let _ = tx.send(io::stdin().read_line(&mut line));
            });
            loop {
                match rx.recv_timeout(Duration::from_millis(150)) {
                    Ok(Ok(_)) => break, // if the input pipe closes, flush our own capture instead of orphaning it
                    Ok(Err(e)) => return Err(format!("Stop input failed: {e}")),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if !recording.is_recording()? {
                            break;
                        }
                    }
                }
            }
            println!("Stopping and validating capture...");
            io::stdout().flush().map_err(|e| e.to_string())?;
            let r = stop_record(recording)?;
            println!(
                "SAVED {} | {} frames | {:.3} s | {}",
                r.name,
                r.frame_count,
                r.duration_ms / 1000.,
                r.csv.display()
            );
            Ok(())
        }
        "list" => {
            let (opts, _) = parse(remaining, &["--records"], false)?;
            for r in list_records(&path(&opts, "--records")?)? {
                println!(
                    "{} | {} | {} frames | {:.3} s | {}",
                    r.name,
                    r.target,
                    r.frame_count,
                    r.duration_ms / 1000.,
                    r.csv.display()
                );
            }
            Ok(())
        }
        "report" => {
            let (opts, open) = parse(remaining, &["--a", "--b", "--web-dir", "--output"], true)?;
            let index = render_report(
                &path(&opts, "--a")?,
                &path(&opts, "--b")?,
                &path(&opts, "--web-dir")?,
                &path(&opts, "--output")?,
            )?;
            println!("REPORT {}", index.display());
            if open {
                open_report(&index)?;
            }
            Ok(())
        }
        _ => {
            usage();
            Err("Unknown command.".into())
        }
    }
}
fn main() {
    if let Err(e) = run() {
        eprintln!("FrameScope: {e}");
        std::process::exit(1);
    }
}
