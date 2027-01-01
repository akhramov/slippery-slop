//! Runs programs in a 9front VM and prints what they say: see `--help`.

fn main() -> std::process::ExitCode {
    vm::main(std::env::args().skip(1).collect())
}
