fn main() {
    std::process::exit(cubex::agent::cli_main(std::env::args().skip(1).collect()));
}
