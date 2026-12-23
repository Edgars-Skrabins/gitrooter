use std::process::ExitCode;

const TOKEN: &str = "secret-token";

fn main() -> ExitCode {
    gitrooter_git::run_askpass(
        std::env::args_os().skip(1),
        |_| Some(TOKEN.to_owned()),
        |_| None,
    )
}
