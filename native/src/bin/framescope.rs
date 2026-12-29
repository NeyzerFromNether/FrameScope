//! FrameScope's portable Windows UI. No renderer, webview, capture polling loop,
//! global hotkeys or game integration. The OS sleeps the event loop until needed.
//! Native callbacks enqueue commands; only the outer loop owns mutable app state.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("FrameScope's recorder requires Windows.");
}
#[cfg(windows)]
fn main() {
    win::run();
}

#[cfg(windows)]
mod win {
    use framescope_core::{
        list_records, render_report, start_record, stop_record, Record, Recording,
    };
    use std::{
        cell::{Cell, RefCell},
        collections::VecDeque,
        ffi::{c_void, OsStr},
        mem,
        os::windows::ffi::OsStrExt,
        path::{Path, PathBuf},
        ptr,
        sync::mpsc,
        thread,
        time::{Instant, SystemTime, UNIX_EPOCH},
    };
    type H = isize;
    type WP = usize;
    type LP = isize;
    #[repr(C)]
    struct Class {
        style: u32,
        proc: Option<unsafe extern "system" fn(H, u32, WP, LP) -> LP>,
        cls_extra: i32,
        wnd_extra: i32,
        inst: H,
        icon: H,
        cursor: H,
        bg: H,
        menu: *const u16,
        name: *const u16,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Pt {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        l: i32,
        t: i32,
        r: i32,
        b: i32,
    }
    #[repr(C)]
    struct Msg {
        h: H,
        msg: u32,
        wp: WP,
        lp: LP,
        time: u32,
        pt: Pt,
        priv_: u32,
    }
    #[repr(C)]
    struct Draw {
        typ: u32,
        id: u32,
        item: u32,
        action: u32,
        state: u32,
        h: H,
        dc: H,
        rect: Rect,
        data: usize,
    }
    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(c: *const Class) -> u16;
        fn CreateWindowExW(
            ex: u32,
            cl: *const u16,
            title: *const u16,
            style: u32,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            parent: H,
            id: H,
            instance: H,
            p: *const c_void,
        ) -> H;
        fn DefWindowProcW(h: H, m: u32, w: WP, l: LP) -> LP;
        fn LoadCursorW(inst: H, name: *const u16) -> H;
        fn LoadIconW(inst: H, name: *const u16) -> H;
        fn ShowWindow(h: H, cmd: i32) -> i32;
        fn UpdateWindow(h: H) -> i32;
        fn DestroyWindow(h: H) -> i32;
        fn GetMessageW(msg: *mut Msg, h: H, min: u32, max: u32) -> i32;
        fn TranslateMessage(m: *const Msg) -> i32;
        fn DispatchMessageW(m: *const Msg) -> LP;
        fn PostQuitMessage(rc: i32);
        fn IsDialogMessageW(h: H, m: *mut Msg) -> i32;
        fn GetDlgCtrlID(h: H) -> i32;
        fn SetFocus(h: H) -> H;
        fn SendMessageW(h: H, m: u32, w: WP, l: LP) -> LP;
        fn PostMessageW(h: H, m: u32, w: WP, l: LP) -> i32;
        fn SetWindowTextW(h: H, s: *const u16) -> i32;
        fn GetWindowTextW(h: H, s: *mut u16, n: i32) -> i32;
        fn EnableWindow(h: H, x: i32) -> i32;
        fn IsWindowEnabled(h: H) -> i32;
        fn SetTimer(h: H, id: usize, ms: u32, callback: usize) -> usize;
        fn KillTimer(h: H, id: usize) -> i32;
        fn DrawTextW(dc: H, text: *const u16, n: i32, r: *mut Rect, flags: u32) -> i32;
        fn FillRect(dc: H, r: *const Rect, b: H) -> i32;
        fn DrawFocusRect(dc: H, r: *const Rect) -> i32;
        fn AdjustWindowRectEx(r: *mut Rect, style: u32, menu: i32, ex: u32) -> i32;
        fn MessageBoxW(h: H, text: *const u16, title: *const u16, flags: u32) -> i32;
    }
    #[link(name = "gdi32")]
    extern "system" {
        fn CreateSolidBrush(color: u32) -> H;
        fn DeleteObject(obj: H) -> i32;
        fn SetBkColor(dc: H, c: u32) -> u32;
        fn SetTextColor(dc: H, c: u32) -> u32;
        fn SetBkMode(dc: H, m: i32) -> i32;
        fn SelectObject(dc: H, obj: H) -> H;
        fn CreateFontW(
            height: i32,
            width: i32,
            esc: i32,
            orient: i32,
            weight: i32,
            italic: u32,
            line: u32,
            strike: u32,
            charset: u32,
            out: u32,
            clip: u32,
            quality: u32,
            pitch: u32,
            face: *const u16,
        ) -> H;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(s: *const u16) -> H;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            parent: H,
            verb: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> H;
    }
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(h: H, key: u32, x: *const i32, n: u32) -> i32;
    }
    const fn rgb(r: u32, g: u32, b: u32) -> u32 {
        r | (g << 8) | (b << 16)
    }
    const BG: u32 = rgb(23, 24, 27);
    const PANEL: u32 = rgb(38, 40, 44);
    const FG: u32 = rgb(241, 241, 239);
    const MUTED: u32 = rgb(170, 173, 179);
    const ACCENT: u32 = rgb(201, 239, 166);
    const PLAY: i32 = 100;
    const STOP: i32 = 101;
    const COMPARE: i32 = 102;
    const TARGET: i32 = 103;
    const A: i32 = 104;
    const B: i32 = 105;
    const CLOCK: i32 = 106;
    const STATUS: i32 = 107;
    const ARCHIVE: i32 = 108;
    const OPEN: i32 = 109;
    const CHILD: u32 = 0x50000000;
    const TAB: u32 = 0x10000;
    const IDLE_DISPATCH: u32 = 0x8001;
    const CONTROLLER: u32 = 0x8002;
    const L_GET: u32 = 0x0188;
    const L_SET: u32 = 0x0186;
    const WS_MAIN: u32 = 0x00CA0000; // caption + system menu + minimize; deliberately never topmost
    fn w(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }
    fn osw(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain(Some(0)).collect()
    }
    fn set(h: H, s: &str) {
        unsafe {
            SetWindowTextW(h, w(s).as_ptr());
        }
    }
    fn get(h: H) -> String {
        let mut buf = [0u16; 300];
        let n = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..(n.max(0) as usize)])
    }
    fn enable(h: H, on: bool) {
        unsafe {
            EnableWindow(h, on as i32);
        }
    }
    #[derive(Clone, Copy)]
    struct Palette {
        bg: H,
        panel: H,
        white: H,
        mute: H,
        accent: H,
        body: H,
        title: H,
        mono: H,
        bold: H,
    }
    impl Palette {
        unsafe fn new() -> Self {
            let font = |size, weight, face: &str| {
                CreateFontW(
                    -size,
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    5,
                    0,
                    w(face).as_ptr(),
                )
            };
            Self {
                bg: CreateSolidBrush(BG),
                panel: CreateSolidBrush(PANEL),
                white: CreateSolidBrush(FG),
                mute: CreateSolidBrush(rgb(52, 54, 57)),
                accent: CreateSolidBrush(ACCENT),
                body: font(15, 400, "Segoe UI"),
                title: font(30, 650, "Segoe UI"),
                mono: font(13, 500, "Consolas"),
                bold: font(15, 600, "Segoe UI"),
            }
        }
    }
    thread_local! {static PAL:Cell<Option<Palette>>=const{Cell::new(None)};static COMMANDS:RefCell<VecDeque<(i32,u16)>>=const{RefCell::new(VecDeque::new())};}
    fn queue(h: H, id: i32, code: u16) {
        COMMANDS.with(|q| q.borrow_mut().push_back((id, code)));
        unsafe {
            PostMessageW(h, IDLE_DISPATCH, 0, 0);
        }
    }
    const CLOSE: i32 = -1;
    const TICK: i32 = -2;
    unsafe extern "system" fn procedure(h: H, msg: u32, wp: WP, lp: LP) -> LP {
        match msg {
            0x0010 => {
                queue(h, CLOSE, 0);
                return 0;
            }
            0x0002 => {
                PostQuitMessage(0);
                return 0;
            }
            0x0111 => {
                queue(h, (wp & 0xffff) as i32, (wp >> 16) as u16);
                return 0;
            }
            0x0113 if wp == 1 => {
                queue(h, TICK, 0);
                return 0;
            }
            IDLE_DISPATCH | CONTROLLER => return 0,
            0x0138 | 0x0133 | 0x0134 => {
                if let Some(p) = PAL.with(Cell::get) {
                    let dc = wp as H;
                    let id = GetDlgCtrlID(lp);
                    let dark = msg != 0x0138 || id == TARGET;
                    let color = if id == CLOCK || id == ARCHIVE {
                        ACCENT
                    } else if [2, 3, 4, 5, 6, 7, 8].contains(&id) {
                        MUTED
                    } else {
                        FG
                    };
                    SetBkColor(dc, if dark { PANEL } else { BG });
                    SetTextColor(dc, color);
                    return if dark { p.panel } else { p.bg };
                }
            }
            0x002b if lp != 0 => {
                if let Some(p) = PAL.with(Cell::get) {
                    let d = &*(lp as *const Draw);
                    if d.typ == 4 {
                        let disabled = d.state & 4 != 0;
                        let pressed = d.state & 1 != 0;
                        let primary = d.id == PLAY as u32 || d.id == COMPARE as u32;
                        let brush = if disabled {
                            p.panel
                        } else if pressed {
                            p.mute
                        } else if primary {
                            p.accent
                        } else {
                            p.white
                        };
                        FillRect(d.dc, &d.rect, brush);
                        let old = SelectObject(d.dc, p.bold);
                        SetBkMode(d.dc, 1);
                        SetTextColor(
                            d.dc,
                            if disabled {
                                rgb(118, 121, 126)
                            } else if pressed {
                                FG
                            } else {
                                BG
                            },
                        );
                        let txt = match d.id as i32 {
                            PLAY => "▶   Play",
                            STOP => "■   Stop",
                            COMPARE => "Сравнить A и B   →",
                            OPEN => "Открыть папку",
                            _ => "",
                        };
                        let mut r = d.rect;
                        DrawTextW(
                            d.dc,
                            w(txt).as_ptr(),
                            -1,
                            &mut r,
                            0x0001 | 0x0004 | 0x0020 | 0x0800,
                        );
                        if d.state & 0x0010 != 0 {
                            r.l += 4;
                            r.t += 4;
                            r.r -= 4;
                            r.b -= 4;
                            DrawFocusRect(d.dc, &r);
                        }
                        SelectObject(d.dc, old);
                        return 1;
                    }
                }
            }
            _ => {}
        }
        DefWindowProcW(h, msg, wp, lp)
    }
    struct Handles {
        h: H,
        target: H,
        play: H,
        stop: H,
        status: H,
        clock: H,
        a: H,
        b: H,
        compare: H,
        archive: H,
        history_hint: H,
        open: H,
    }
    fn elapsed(sec: u64) -> String {
        format!("{:02}:{:02}:{:02}", sec / 3600, (sec / 60) % 60, sec % 60)
    }
    fn root_path() -> Result<PathBuf, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        for a in exe.ancestors().skip(1).take(7) {
            if a.join("index.html").is_file() && a.join("core.js").is_file() {
                return Ok(a.to_owned());
            }
        }
        Err("Не вижу index.html и core.js рядом с приложением. Распакуйте весь архив FrameScope в одну папку.".into())
    }
    unsafe fn child(
        h: H,
        cl: &str,
        s: &str,
        id: i32,
        rect: (i32, i32, i32, i32),
        style: u32,
        font: H,
    ) -> H {
        let (x, y, width, height) = rect;
        let handle = CreateWindowExW(
            0,
            w(cl).as_ptr(),
            w(s).as_ptr(),
            CHILD | style,
            x,
            y,
            width,
            height,
            h,
            id as H,
            GetModuleHandleW(ptr::null()),
            ptr::null(),
        );
        if handle != 0 {
            SendMessageW(handle, 0x0030, font as usize, 1);
        }
        handle
    }
    fn add(h: H, text: &str) {
        unsafe {
            SendMessageW(h, 0x0180, 0, w(text).as_ptr() as LP);
        }
    }
    fn sel(h: H) -> Option<usize> {
        let n = unsafe { SendMessageW(h, L_GET, 0, 0) };
        if n < 0 {
            None
        } else {
            Some(n as usize)
        }
    }
    fn open_path(h: H, path: &Path) -> Result<(), String> {
        if !path.exists() {
            return Err("Путь не найден.".into());
        }
        let ret = unsafe {
            ShellExecuteW(
                h,
                w("open").as_ptr(),
                osw(path.as_os_str()).as_ptr(),
                ptr::null(),
                ptr::null(),
                1,
            )
        };
        if ret <= 32 {
            Err(format!(
                "Не удалось открыть {} (код {}).",
                path.display(),
                ret
            ))
        } else {
            Ok(())
        }
    }
    enum Event {
        Started(Result<Recording, String>),
        Saved(Result<Record, String>),
        Report(Result<PathBuf, String>),
    }
    enum Mode {
        Idle,
        Starting,
        Active(Recording, Instant),
        Saving,
        Comparing,
    }
    struct App {
        ui: Handles,
        root: PathBuf,
        mode: Mode,
        records: Vec<Record>,
        closing: bool,
        qa_quiet: bool,
        qa_no_browser: bool,
        tx: mpsc::Sender<Event>,
    }
    impl App {
        fn post(&self, job: impl FnOnce() -> Event + Send + 'static) {
            let t = self.tx.clone();
            let h = self.ui.h;
            thread::spawn(move || {
                let e = job();
                if t.send(e).is_ok() {
                    unsafe {
                        PostMessageW(h, CONTROLLER, 0, 0);
                    }
                }
            });
        }
        fn controls(&self) {
            let idle = matches!(self.mode, Mode::Idle);
            let active = matches!(self.mode, Mode::Active(..));
            enable(self.ui.target, idle);
            enable(self.ui.play, idle);
            enable(self.ui.stop, active);
            enable(self.ui.a, idle && !self.records.is_empty());
            enable(self.ui.b, idle && !self.records.is_empty());
            enable(
                self.ui.compare,
                idle && matches!((sel(self.ui.a),sel(self.ui.b)),(Some(a),Some(b)) if a!=b&&a<self.records.len()&&b<self.records.len()),
            );
            enable(self.ui.open, idle && self.root.join("records").is_dir());
        }
        fn history(&mut self, focus: Option<u32>) -> Result<(), String> {
            let dir = self.root.join("records");
            let a = sel(self.ui.a)
                .and_then(|i| self.records.get(i))
                .map(|r| r.number);
            let b = sel(self.ui.b)
                .and_then(|i| self.records.get(i))
                .map(|r| r.number);
            self.records = if dir.exists() {
                list_records(&dir)?
            } else {
                vec![]
            };
            self.records.sort_by_key(|r| r.number);
            let n = self.records.len();
            for list in [self.ui.a, self.ui.b] {
                unsafe {
                    SendMessageW(list, 0x0184, 0, 0);
                }
                for r in &self.records {
                    let sec = (r.duration_ms.max(0.0) / 1000.0).round() as u64;
                    add(
                        list,
                        &format!("  №{}   ·   {}   ·   {}", r.number, elapsed(sec), r.target),
                    );
                }
            }
            let ix =
                |k: Option<u32>| k.and_then(|k| self.records.iter().position(|r| r.number == k));
            let i_a = ix(a).unwrap_or(n.saturating_sub(2));
            let i_b = ix(focus).or_else(|| ix(b)).unwrap_or(n.saturating_sub(1));
            if n > 0 {
                let i_a = if i_a == i_b && n > 1 {
                    if i_b == 0 {
                        1
                    } else {
                        i_b - 1
                    }
                } else {
                    i_a
                };
                unsafe {
                    SendMessageW(self.ui.a, L_SET, i_a, 0);
                    SendMessageW(self.ui.b, L_SET, i_b, 0);
                }
            }
            set(self.ui.archive, &format!("ИСТОРИЯ   /   {:02}", n));
            set(
                self.ui.history_hint,
                match n {
                    0 => "Здесь появятся записи после нажатия Stop.",
                    1 => "Сохраните ещё одну запись, чтобы сравнить FPS.",
                    _ => "Выберите две разные записи для сравнения.",
                },
            );
            Ok(())
        }
        fn stop(&mut self) {
            let old = mem::replace(&mut self.mode, Mode::Saving);
            if let Mode::Active(r, started) = old {
                unsafe {
                    KillTimer(self.ui.h, 1);
                }
                set(self.ui.clock, &elapsed(started.elapsed().as_secs()));
                set(self.ui.status, "Сохраняю запись на диске…");
                self.controls();
                self.post(move || Event::Saved(stop_record(r)));
            } else {
                self.mode = old;
            }
        }
        fn command(&mut self, id: i32, code: u16) {
            match id {
                CLOSE => match self.mode {
                    Mode::Idle => unsafe {
                        DestroyWindow(self.ui.h);
                    },
                    Mode::Active(..) => {
                        self.closing = true;
                        self.stop();
                    }
                    _ => {
                        self.closing = true;
                        set(self.ui.status, "Закроюсь, когда операция завершится.");
                    }
                },
                TICK => {
                    let mut ended = false;
                    if let Mode::Active(ref mut rec, start) = self.mode {
                        set(self.ui.clock, &elapsed(start.elapsed().as_secs()));
                        ended = !matches!(rec.is_recording(), Ok(true));
                    }
                    if ended {
                        self.stop();
                    }
                }
                PLAY if code == 0 && matches!(self.mode, Mode::Idle) => {
                    let target = get(self.ui.target).trim().to_owned();
                    if target.is_empty() {
                        set(
                            self.ui.status,
                            "Введите имя процесса игры, например deadlock.exe.",
                        );
                        return;
                    }
                    let pm = self.root.join("tools").join("PresentMon-2.6.1-x64.exe");
                    let db = self.root.join("records");
                    self.mode = Mode::Starting;
                    self.closing = false;
                    set(self.ui.status, "Подключаю счётчик кадров…");
                    set(self.ui.clock, "00:00:00");
                    self.controls();
                    self.post(move || Event::Started(start_record(&pm, &db, &target)));
                }
                STOP if code == 0 && matches!(self.mode, Mode::Active(..)) => self.stop(),
                A | B if code == 1 => self.controls(),
                COMPARE if code == 0 && matches!(self.mode, Mode::Idle) => {
                    if let (Some(a), Some(b)) = (sel(self.ui.a), sel(self.ui.b)) {
                        if a != b && a < self.records.len() && b < self.records.len() {
                            let ar = &self.records[a];
                            let br = &self.records[b];
                            let root = self.root.clone();
                            let out = root.join("reports").join(format!(
                                "A{}-B{}-{}",
                                ar.number,
                                br.number,
                                SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .unwrap_or_default()
                                    .as_nanos()
                            ));
                            let (a, b) = (ar.csv.clone(), br.csv.clone());
                            self.mode = Mode::Comparing;
                            set(self.ui.status, "Готовлю локальный отчёт для браузера…");
                            self.controls();
                            self.post(move || {
                                Event::Report(
                                    std::fs::create_dir_all(root.join("reports"))
                                        .map_err(|e| e.to_string())
                                        .and_then(|_| render_report(&a, &b, &root, &out)),
                                )
                            });
                        }
                    }
                }
                OPEN if code == 0 && matches!(self.mode, Mode::Idle) => {
                    if let Err(e) = open_path(self.ui.h, &self.root.join("records")) {
                        set(self.ui.status, &e);
                    }
                }
                _ => {}
            }
        }
        fn failed(&mut self, e: String) {
            self.closing = false;
            self.mode = Mode::Idle;
            set(self.ui.status, &format!("Не удалось завершить: {e}"));
            set(self.ui.h, "FrameScope 0.2");
            self.controls();
            if !self.qa_quiet {
                unsafe {
                    MessageBoxW(
                        self.ui.h,
                        w(&e).as_ptr(),
                        w("FrameScope · подробности").as_ptr(),
                        0x30,
                    );
                }
            }
        }
        fn event(&mut self, e: Event) {
            match e {
                Event::Started(Ok(r)) => {
                    self.mode = Mode::Active(r, Instant::now());
                    set(self.ui.h, "●  Запись  |  FrameScope 0.2");
                    set(
                        self.ui.status,
                        "Идёт запись. Можно свернуть окно и играть до нажатия Stop.",
                    );
                    unsafe {
                        SetTimer(self.ui.h, 1, 1000, 0);
                    }
                    self.controls();
                    if self.closing {
                        self.stop();
                    }
                }
                Event::Saved(Ok(r)) => {
                    self.mode = Mode::Idle;
                    set(self.ui.h, "FrameScope 0.2");
                    set(
                        self.ui.status,
                        &format!(
                            "Запись {} сохранена: {} кадров, {}.",
                            r.number,
                            r.frame_count,
                            elapsed((r.duration_ms.max(0.0) / 1000.0).round() as u64)
                        ),
                    );
                    if let Err(e) = self.history(Some(r.number)) {
                        self.failed(e);
                        return;
                    }
                    self.controls();
                    if self.closing {
                        unsafe {
                            DestroyWindow(self.ui.h);
                        }
                    }
                }
                Event::Report(Ok(path)) => {
                    self.mode = Mode::Idle;
                    if self.closing {
                        unsafe {
                            DestroyWindow(self.ui.h);
                        }
                    } else if self.qa_no_browser {
                        set(
                            self.ui.status,
                            &format!("Отчёт сохранён: {}", path.display()),
                        );
                        self.controls();
                    } else {
                        match open_path(self.ui.h, &path) {
                            Ok(()) => set(
                                self.ui.status,
                                "Отчёт открыт в браузере. Копия сохранена в папке reports.",
                            ),
                            Err(e) => self.failed(e),
                        }
                        self.controls();
                    }
                }
                Event::Started(Err(e)) | Event::Saved(Err(e)) | Event::Report(Err(e)) => {
                    self.failed(e)
                }
            }
        }
    }
    pub fn run() {
        unsafe {
            let smoke = std::env::args_os().skip(1).any(|s| s == "--ui-smoke");
            let qa_no_browser =
                std::env::var_os("FRAMESCOPE_QA_NO_OPEN_REPORT").is_some_and(|v| v == "1");
            let hidden = qa_no_browser && std::env::args_os().skip(1).any(|s| s == "--ui-hidden");
            let fail = |e: &str| {
                if !smoke && !hidden {
                    MessageBoxW(0, w(e).as_ptr(), w("FrameScope").as_ptr(), 0x10);
                }
                std::process::exit(1);
            };
            let root = root_path().unwrap_or_else(|e| {
                fail(&e);
                unreachable!()
            });
            let p = Palette::new();
            PAL.with(|a| a.set(Some(p)));
            let class = w("FrameScope.ManualRecorder.2");
            let inst = GetModuleHandleW(ptr::null());
            let c = Class {
                style: 3,
                proc: Some(procedure),
                cls_extra: 0,
                wnd_extra: 0,
                inst,
                icon: LoadIconW(0, 32512usize as *const u16),
                cursor: LoadCursorW(0, 32512usize as *const u16),
                bg: p.bg,
                menu: ptr::null(),
                name: class.as_ptr(),
            };
            if RegisterClassW(&c) == 0 {
                fail("Не удалось зарегистрировать главное окно.");
            }
            let mut bounds = Rect {
                l: 0,
                t: 0,
                r: 642,
                b: 436,
            };
            AdjustWindowRectEx(&mut bounds, WS_MAIN, 0, 0);
            let h = CreateWindowExW(
                0,
                class.as_ptr(),
                w("FrameScope 0.2").as_ptr(),
                WS_MAIN,
                i32::MIN,
                i32::MIN,
                bounds.r - bounds.l,
                bounds.b - bounds.t,
                0,
                0,
                inst,
                ptr::null(),
            );
            if h == 0 {
                fail("Не удалось открыть окно FrameScope.");
            }
            let yes = 1;
            if DwmSetWindowAttribute(h, 20, &yes, 4) < 0 {
                DwmSetWindowAttribute(h, 19, &yes, 4);
            }
            let label =
                |s: &str, id, x, y, ww, hh, f| child(h, "STATIC", s, id, (x, y, ww, hh), 0, f);
            let button = |s: &str, id, x, y, ww, hh| {
                child(h, "BUTTON", s, id, (x, y, ww, hh), TAB | 0x000b, p.bold)
            };
            label("FrameScope", 1, 22, 12, 212, 41, p.title);
            label("0.2   /   ЛОКАЛЬНЫЙ РЕКОРДЕР", 2, 218, 25, 275, 20, p.mono);
            let clock = label("00:00:00", CLOCK, 519, 24, 111, 21, p.mono);
            label("01   /   ПРОЦЕСС ИГРЫ", 3, 24, 70, 169, 18, p.mono);
            let target = child(
                h,
                "EDIT",
                "deadlock.exe",
                TARGET,
                (24, 95, 246, 30),
                TAB | 0x0080 | 0x00800000,
                p.body,
            );
            SendMessageW(target, 0x00c5, 220, 0);
            SendMessageW(target, 0x00d3, 3, 0x00080008);
            let play = button("Play", PLAY, 287, 90, 153, 39);
            let stop = button("Stop", STOP, 452, 90, 166, 39);
            let status = label(
                "Нажмите Play и играйте. Stop сохранит запись. Таймера остановки нет.",
                STATUS,
                24,
                141,
                593,
                39,
                p.body,
            );
            let archive = label("ИСТОРИЯ   /   00", ARCHIVE, 24, 191, 169, 20, p.mono);
            let history_hint = label(
                "Здесь появятся записи после нажатия Stop.",
                4,
                207,
                190,
                405,
                21,
                p.body,
            );
            label("A   /   БАЗА", 5, 24, 229, 280, 18, p.mono);
            label("B   /   СРАВНЕНИЕ", 6, 328, 229, 290, 18, p.mono);
            let lst = |id, x| {
                child(
                    h,
                    "LISTBOX",
                    "",
                    id,
                    (x, 252, 290, 104),
                    TAB | 0x00200000 | 0x0100 | 0x0001,
                    p.body,
                )
            };
            let a = lst(A, 24);
            let b = lst(B, 328);
            let compare = button("Сравнить A и B", COMPARE, 24, 372, 278, 37);
            let open = button("Открыть папку", OPEN, 328, 372, 173, 37);
            label("OFFLINE", 8, 544, 385, 75, 20, p.mono);
            for v in [
                clock, target, play, stop, status, archive, a, b, compare, open,
            ] {
                if v == 0 {
                    fail("Не удалось создать элементы интерфейса.");
                }
            }
            let (tx, rx) = mpsc::channel();
            let mut app = App {
                ui: Handles {
                    h,
                    target,
                    play,
                    stop,
                    status,
                    clock,
                    a,
                    b,
                    compare,
                    archive,
                    history_hint,
                    open,
                },
                root,
                mode: Mode::Idle,
                records: vec![],
                closing: false,
                qa_quiet: hidden || smoke,
                qa_no_browser,
                tx,
            };
            if let Err(e) = app.history(None) {
                set(status, &e);
            }
            app.controls();
            if smoke {
                let mut ok = IsWindowEnabled(play) != 0
                    && IsWindowEnabled(stop) == 0
                    && get(target) == "deadlock.exe";
                if app.records.len() < 2 {
                    ok &= IsWindowEnabled(compare) == 0;
                }
                // Exercise an actual hidden Win32 command without starting a capture or opening other apps.
                SendMessageW(h, 0x0111, (1usize << 16) | A as usize, a);
                PostMessageW(h, 0x0010, 0, 0);
                if !ok {
                    std::process::exit(2);
                }
            } else if !hidden {
                ShowWindow(h, 1);
                UpdateWindow(h);
                SetFocus(play);
            }
            let mut msg: Msg = mem::zeroed();
            while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                if IsDialogMessageW(h, &mut msg) == 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                loop {
                    let cmd = COMMANDS.with(|q| q.borrow_mut().pop_front());
                    if let Some((id, code)) = cmd {
                        app.command(id, code);
                    } else {
                        break;
                    }
                }
                while let Ok(event) = rx.try_recv() {
                    app.event(event);
                }
            }
            for obj in [
                p.panel, p.white, p.mute, p.accent, p.body, p.title, p.mono, p.bold,
            ] {
                if obj != 0 {
                    DeleteObject(obj);
                }
            }
        }
    }
}
