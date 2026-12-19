//! Minimal CEF 158 subprocess helper (`slat-engine-helper`).

fn main() {
    let Ok(exe) = std::env::current_exe() else {
        std::process::exit(1);
    };

    #[cfg(target_os = "macos")]
    let _sandbox = {
        let mut sb = cef::sandbox::Sandbox::new();
        let args = cef::args::Args::new();
        sb.initialize(args.as_main_args());
        sb
    };

    let loader = cef::library_loader::LibraryLoader::new(&exe, true);
    if !loader.load() {
        std::process::exit(1);
    }
    let _ = cef::api_hash(cef::sys::CEF_API_VERSION_LAST, 0);

    let args = cef::args::Args::new();
    let code = cef::execute_process(Some(args.as_main_args()), None, std::ptr::null_mut());
    std::process::exit(code);
}
