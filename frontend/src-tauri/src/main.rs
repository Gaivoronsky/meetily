#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

fn main() {
    // Claude starts the app this way to read meetings; no window is opened.
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|flag| flag == app_lib::claude::SERVER_FLAG) {
        let Some(data_dir) = args.next() else {
            eprintln!("The directory with the Meetily data is missing");
            std::process::exit(2);
        };
        if let Err(error) = app_lib::claude::serve(data_dir.as_ref()) {
            eprintln!("Meetily MCP server: {:#}", error);
            std::process::exit(1);
        }
        return;
    }

    app_lib::run();
}
