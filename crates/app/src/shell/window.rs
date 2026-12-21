//! The main window, and its replacement when WebView2 crashes.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use app::backend::Backend;
use tauri::{AppHandle, Manager, WebviewWindowBuilder, webview::PageLoadEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

pub const MAIN: &str = "main";
const CHECK_EVERY: Duration = Duration::from_secs(1);
const MAX_REOPENS: u32 = 3;
const CRASHING: &str = "界面组件（WebView2）连续崩溃。\n\n\
    常见原因是 RivaTuner（RTSS）或微星小飞机的屏显插件。\
    请在 RTSS 里添加 msedgewebview2.exe，把它的 Application detection level 设为 None，再重新打开安装器。";

/// Set while the crashed window is being replaced, when the app has no window but must keep running.
#[derive(Default)]
pub struct Reopening(AtomicBool);

impl Reopening {
    pub fn active(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// The window stays hidden until its page has loaded, so no blank page shows first.
pub fn open(app: &AppHandle) -> tauri::Result<()> {
    let config = &app.config().app.windows[0];
    WebviewWindowBuilder::from_config(app, config)?
        // Without this, pasting from the text menu brings up the WebView2 permission prompt.
        .enable_clipboard_access()
        .on_page_load(|window, page| {
            if page.event() == PageLoadEvent::Finished {
                let _ = window.show();
            }
        })
        .build()?;
    Ok(())
}

/// WebView2 runs in a process of its own. When that crashes, which overlays such as RTSS can cause,
/// the window stays up as a frozen picture; this replaces it. Running jobs are not affected.
pub fn watch(app: AppHandle) {
    thread::spawn(move || {
        let mut reopens = 0;
        loop {
            thread::sleep(CHECK_EVERY);
            // A page that is just loading can drop one script as well.
            if !crashed(&app) || !crashed(&app) {
                continue;
            }
            if reopens == MAX_REOPENS {
                return give_up(&app);
            }
            reopens += 1;
            if reopen(&app).is_err() {
                return give_up(&app);
            }
        }
    });
}

/// A dead webview refuses the script and drops the callback; a busy one just answers later.
fn crashed(app: &AppHandle) -> bool {
    let Some(window) = app.get_webview_window(MAIN) else {
        return false;
    };
    let (answer, answered) = mpsc::channel();
    let sent = window.eval_with_callback("1", move |_| {
        let _ = answer.send(());
    });
    sent.is_ok() && answered.recv_timeout(CHECK_EVERY) == Err(mpsc::RecvTimeoutError::Disconnected)
}

fn reopen(app: &AppHandle) -> tauri::Result<()> {
    let reopening = app.state::<Reopening>();
    reopening.0.store(true, Ordering::SeqCst);
    if let Some(window) = app.get_webview_window(MAIN) {
        window.destroy()?;
    }
    while app.get_webview_window(MAIN).is_some() {
        thread::sleep(Duration::from_millis(20));
    }
    let opened = open(app);
    reopening.0.store(false, Ordering::SeqCst);
    opened
}

fn give_up(app: &AppHandle) {
    app.dialog()
        .message(CRASHING)
        .title("GTA5 中文字体包")
        .kind(MessageDialogKind::Error)
        .blocking_show();
    while app.state::<Arc<Backend>>().busy() {
        thread::sleep(CHECK_EVERY);
    }
    app.exit(0);
}
