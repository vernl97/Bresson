fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(feature = "cli")]
    {
        let first = args.first().map(String::as_str).unwrap_or("");
        if matches!(
            first,
            "convert" | "scan-prep" | "synth" | "help" | "--help" | "-h"
        ) {
            if let Err(e) = nlp_studio::cli::run(args) {
                eprintln!("error: {e:#}");
                std::process::exit(1);
            }
            return;
        }
    }
    #[cfg(feature = "gui")]
    {
        let open = args.first().map(std::path::PathBuf::from);
        if let Err(e) = nlp_studio::app::run(open) {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
    #[cfg(not(feature = "gui"))]
    {
        let _ = args;
        eprintln!("error: built without the `gui` feature");
        std::process::exit(1);
    }
}
