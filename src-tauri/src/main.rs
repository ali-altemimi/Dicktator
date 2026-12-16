// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--headless") {
        // No windows, no tray: for the Steam Deck's Game Mode. Anything after
        // "--" is a game to run; Dictator exits when it does.
        let game = args.iter().skip(2).skip_while(|a| *a == "--").cloned().collect::<Vec<_>>();
        std::process::exit(dictator_lib::run_headless(&game));
    }
    #[cfg(target_os = "linux")]
    if std::env::var_os("__NV_DISABLE_EXPLICIT_SYNC").is_none() {
        // NVIDIA + WebKitGTK on Wayland: with explicit sync on, the overlay either
        // crashes ("Missing acquire timeline") or repaints only partially.
        // Only NVIDIA's driver reads this variable, so it's harmless elsewhere.
        // SAFETY: first thing in main, before any other thread exists.
        unsafe { std::env::set_var("__NV_DISABLE_EXPLICIT_SYNC", "1") };
    }
    dictator_lib::run()
}
