fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(feature = "cli")]
    {
        if let Err(e) = nlp_studio::cli::run(args) {
            eprintln!("error: {e:#}");
            std::process::exit(1);
        }
    }
    #[cfg(not(feature = "cli"))]
    {
        let _ = args;
        eprintln!("error: built without the `cli` feature");
        std::process::exit(1);
    }
}
