#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

fn main() {
    // Claude starts the app this way to read meetings; no window is opened.
    let mut args = std::env::args_os().skip(1);
    let flag = args.next();
    // A coding agent runs this and waits for the answer of the user
    if flag.as_ref().is_some_and(|flag| flag == app_lib::agents::HOOK_FLAG) {
        if let Some(data_dir) = args.next() {
            let agent = args.next().map(|agent| agent.to_string_lossy().into_owned());
            app_lib::agents::run_hook(data_dir.as_ref(), agent.as_deref());
        }
        return;
    }
    if flag.as_ref().is_some_and(|flag| flag == app_lib::cli::FLAG) {
        let words: Vec<String> = args.map(|word| word.to_string_lossy().into_owned()).collect();
        if let Err(error) = app_lib::cli::run(&words) {
            eprintln!("meetily: {:#}", error);
            std::process::exit(1);
        }
        return;
    }
    if flag.is_some_and(|flag| flag == app_lib::claude::SERVER_FLAG) {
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
