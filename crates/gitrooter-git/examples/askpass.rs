use std::process::ExitCode;

fn main() -> ExitCode {
    gitrooter_git::run_askpass(std::env::args_os().skip(1), |_| None)
}
