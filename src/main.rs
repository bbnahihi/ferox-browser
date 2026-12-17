#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adblock_engine;
mod app;
mod extensions;
mod importer;
mod ipc;
mod media_bridge;
mod os_integration;
mod reader_mode;
mod storage;
mod ui_assets;
mod updater;
mod url_cleaner;
mod webview;
mod window;
mod youtube_adblock;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{mpsc, Arc, RwLock};

use directories::ProjectDirs;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, TranslateMessage, MSG,
};

use adblock_engine::AdblockEngine;
use app::{AppEvent, BrowserApp};
use storage::Storage;
use webview::create_environment;
use window::BrowserWindow;

fn resolve_data_dir(dev_mode: bool) -> PathBuf {
    let base = if let Some(proj) = ProjectDirs::from("app", "Ferox", "FeroxBrowser") {
        proj.data_local_dir().to_path_buf()
    } else if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("FeroxBrowser")
    } else {
        PathBuf::from(".").join("FeroxData")
    };
    if dev_mode {
        base.join("data-dev")
    } else {
        base
    }
}

fn main() {
    let cli = os_integration::parse_cli_args(std::env::args().skip(1));
    let _instance_guard = match os_integration::acquire_single_instance(&cli.urls, cli.dev_mode) {
        os_integration::StartupInstance::Primary(guard) => guard,
        os_integration::StartupInstance::ForwardedToExisting => return,
    };

    BrowserWindow::init_dpi();
    unsafe {
        if OleInitialize(None).is_err() {
            eprintln!("OleInitialize failed");
            return;
        }
    }

    let data_dir = resolve_data_dir(cli.dev_mode);
    let _ = std::fs::create_dir_all(&data_dir);
    let ui_dir = match ui_assets::ensure_ui_dir(&data_dir) {
        Ok(dir) => dir,
        Err(err) => {
            eprintln!("Không khởi tạo được thư mục UI: {}", err);
            return;
        }
    };

    let storage = match Storage::open(&data_dir.join("ferox.db")) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("Không mở được cơ sở dữ liệu SQLite: {}", err);
            return;
        }
    };

    let settings = storage.load_settings();
    let adblock_dir = data_dir.join("adblock");
    let ab_enabled = settings.adblock_enabled;
    let ab_cosmetic = settings.cosmetic_filtering;
    let ab_whitelist = storage.list_whitelist();
    let ab_custom_rules = storage.list_custom_rules();
    let ab_prefs = storage.list_filter_list_prefs();
    let ab_total_blocked = storage.get_total_blocked();

    let adblock_handle = std::thread::spawn(move || {
        Arc::new(RwLock::new(AdblockEngine::new(
            adblock_dir,
            ab_enabled,
            ab_cosmetic,
            ab_whitelist,
            ab_custom_rules,
            ab_prefs,
            ab_total_blocked,
        )))
    });

    let env = match create_environment(&data_dir.join("profile")) {
        Ok(e) => e,
        Err(err) => {
            eprintln!("{}", err);
            return;
        }
    };

    let (tx, rx) = mpsc::channel::<AppEvent>();
    let window = match BrowserWindow::create(tx.clone(), cli.dev_mode) {
        Ok(w) => w,
        Err(err) => {
            eprintln!("Không tạo được cửa sổ chính: {:?}", err);
            return;
        }
    };

    let adblock = match adblock_handle.join() {
        Ok(ab) => ab,
        Err(_) => {
            eprintln!("Không khởi tạo được AdBlock engine");
            return;
        }
    };

    let app = match BrowserApp::new(
        data_dir,
        ui_dir,
        window,
        env,
        storage,
        adblock,
        settings,
        cli.urls,
        tx,
    ) {
        Ok(a) => a,
        Err(err) => {
            eprintln!("Không khởi tạo được Ferox Browser: {}", err);
            return;
        }
    };
    let app = Rc::new(RefCell::new(app));
    let app_for_resize = Rc::clone(&app);
    window::set_resize_callback(Box::new(move |push_state| {
        if let Ok(mut guard) = app_for_resize.try_borrow_mut() {
            guard.handle_live_resize(push_state);
        }
    }));
    let app_for_mp_resize = Rc::clone(&app);
    window::set_miniplayer_resize_callback(Box::new(move |w, h| {
        if let Ok(mut guard) = app_for_mp_resize.try_borrow_mut() {
            guard.handle_miniplayer_resize(w, h);
        }
    }));

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);

            let mut guard = app.borrow_mut();
            while let Ok(ev) = rx.try_recv() {
                guard.handle_event(ev);
            }
            guard.drain_background_results();
            guard.flush_ui_updates();
        }
    }
    window::clear_miniplayer_resize_callback();
    window::clear_resize_callback();
}
