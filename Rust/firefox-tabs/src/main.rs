fn main() {
    std::process::exit(firefox_tabs::cli::run(std::env::args_os().collect()));
}
