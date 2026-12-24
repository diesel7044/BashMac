fn main() {
    let mut argv = std::env::args_os();
    let full = argv.next().map(std::path::PathBuf::from);
    let invoked = full
        .as_ref()
        .and_then(|p| std::path::Path::new(&p).file_name().map(|s| s.to_owned()))
        .and_then(|s| s.into_string().ok());
    let args: Result<Vec<String>, _> = argv.map(|s| s.into_string()).collect();
    let code = match args {
        Ok(a) if a.is_empty()
            && invoked.as_deref() == Some("BashMac")
            && bashmac_native::opened_from_finder() => {
            bashmac_native::app_entry("window")
        }
        Ok(a) => match invoked.as_deref() {
            Some(n) if bashmac_native::pilot_entry_name(n) => {
                bashmac_native::pilot_named_entry(full.as_deref().unwrap(), n, &a)
            }
            Some(n) if bashmac_native::pilot_shim_name(n) => bashmac_native::pilot_shim(n, &a),
            _ => bashmac_native::command(&a),
        },
        Err(_) => {
            eprintln!("Blocked before execution on macOS: this invocation contains non-UTF-8 data; no verified translation.");
            126
        }
    };
    std::process::exit(code);
}
