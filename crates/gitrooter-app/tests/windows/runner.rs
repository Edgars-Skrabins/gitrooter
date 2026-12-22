use std::future::Future;
use std::pin::Pin;
use std::process::{Command, ExitCode};
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use tempfile::TempDir;

use crate::driver::App;

const SCENARIO_VARIABLE: &str = "GITROOTER_WINDOW_SCENARIO";
pub const GLOBAL_CONFIG_VARIABLE: &str = "GIT_CONFIG_GLOBAL";
const PARALLEL: usize = 4;
const TIMEOUT: Duration = Duration::from_secs(180);

type Finished = Pin<Box<dyn Future<Output = ()>>>;
pub type Scenario = (&'static str, fn(Rc<App>) -> Finished);

pub fn run(scenarios: &[Scenario]) -> ExitCode {
    if let Ok(name) = std::env::var(SCENARIO_VARIABLE) {
        let scenario = scenarios.iter().find(|(known, _)| *known == name).unwrap();
        run_here(scenario.1);
        return ExitCode::SUCCESS;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--list") {
        for (name, _) in scenarios {
            println!("{name}: test");
        }
        return ExitCode::SUCCESS;
    }
    let filters: Vec<&String> = args.iter().filter(|arg| !arg.starts_with('-')).collect();
    let chosen: Vec<&str> = scenarios
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| filters.is_empty() || filters.iter().any(|part| name.contains(*part)))
        .collect();
    let failures = run_in_processes(&chosen);
    for (name, output) in &failures {
        println!("\n---- {name} ----\n{output}");
    }
    let verdict = if failures.is_empty() { "ok" } else { "FAILED" };
    println!(
        "\ntest result: {verdict}. {} passed; {} failed; 0 ignored; 0 measured; {} filtered out\n",
        chosen.len() - failures.len(),
        failures.len(),
        scenarios.len() - chosen.len()
    );
    ExitCode::from(u8::from(!failures.is_empty()))
}

fn run_in_processes(names: &[&str]) -> Vec<(String, String)> {
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..PARALLEL {
            scope.spawn(|| {
                while let Some(name) = names.get(next.fetch_add(1, Ordering::SeqCst)) {
                    let home = TempDir::new().unwrap();
                    let output = Command::new(std::env::current_exe().unwrap())
                        .env(SCENARIO_VARIABLE, name)
                        .env(GLOBAL_CONFIG_VARIABLE, home.path().join("gitconfig"))
                        .output()
                        .unwrap();
                    let passed = output.status.success();
                    println!("test {name} ... {}", if passed { "ok" } else { "FAILED" });
                    if !passed {
                        let text = String::from_utf8_lossy(&output.stderr).into_owned();
                        failures.lock().unwrap().push(((*name).to_owned(), text));
                    }
                }
            });
        }
    });
    failures.into_inner().unwrap()
}

fn run_here(scenario: fn(Rc<App>) -> Finished) {
    static FINISHED: AtomicBool = AtomicBool::new(false);
    std::thread::spawn(|| {
        std::thread::sleep(TIMEOUT);
        eprintln!("the scenario did not finish in {TIMEOUT:?}");
        std::process::exit(1);
    });
    i_slint_backend_testing::init_integration_test_with_system_time();
    let app = App::new();
    let running = Rc::clone(&app);
    slint::spawn_local(async move {
        scenario(running).await;
        FINISHED.store(true, Ordering::SeqCst);
        slint::quit_event_loop().unwrap();
    })
    .unwrap();
    slint::run_event_loop_until_quit().unwrap();
    assert!(FINISHED.load(Ordering::SeqCst));
    app.shutdown();
}
