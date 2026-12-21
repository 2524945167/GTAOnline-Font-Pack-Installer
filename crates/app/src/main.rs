//! Entry point: parses launch mode and runs either the Tauri window or the local HTTP shell.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod shell;

use std::{env, process::ExitCode, time::Duration};

use shell::{
    Mode, build_options,
    http::{HttpConfig, dev_token, generate_token},
    parse_args,
};

const BROWSER_IDLE_TIMEOUT: Duration = Duration::from_secs(30);

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    let cli = match parse_args(&args) {
        Ok(cli) => cli,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    if args.iter().any(|arg| arg == update::AFTER_UPDATE) {
        update::wait_for_previous();
    }
    let options = build_options(cli.open_file);

    let result = match cli.mode {
        Mode::Tauri => {
            shell::tauri::run(options);
            Ok(())
        }
        Mode::Browser => generate_token().and_then(|token| {
            shell::http::run(
                options,
                HttpConfig {
                    port: 0,
                    token,
                    print_token: false,
                    open_browser: true,
                    allow_vite_cors: false,
                    idle_timeout: Some(BROWSER_IDLE_TIMEOUT),
                    web_root: cli.web_root,
                },
            )
        }),
        Mode::Serve(port) => dev_token().and_then(|(token, print_token)| {
            shell::http::run(
                options,
                HttpConfig {
                    port,
                    token,
                    print_token,
                    open_browser: false,
                    allow_vite_cors: true,
                    idle_timeout: None,
                    web_root: cli.web_root,
                },
            )
        }),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
