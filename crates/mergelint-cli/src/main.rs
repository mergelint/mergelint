mod plugins;

use mergelint_engine::Judgment;
use std::io::{self, Write};
use std::process::ExitCode;

const USAGE: &str = "Usage: mergelint <command>

Commands:
  rules      List the rules and presets the installed plugins define
  --version  Print the version
";

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["--version"] => say(&format!("mergelint {}\n", env!("CARGO_PKG_VERSION"))),
        ["rules"] => match plugins::registry() {
            Ok(registry) => {
                let mut text = String::new();
                for rule in registry.rules() {
                    let asks = match rule.judgment {
                        Judgment::Answer(_) => " (asks an oracle)",
                        Judgment::Facts(_) => "",
                    };
                    text.push_str(&format!("{}  {}{asks}\n", rule.id, rule.summary));
                }
                for preset in registry.presets() {
                    text.push_str(&format!("preset {preset}\n"));
                }
                say(&text)
            }
            Err(error) => fail(&format!("mergelint: {error}\n"), 1),
        },
        _ => fail(USAGE, 2),
    }
}

fn say(text: &str) -> ExitCode {
    match io::stdout().lock().write_all(text.as_bytes()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::from(1),
    }
}

fn fail(text: &str, code: u8) -> ExitCode {
    let _ = io::stderr().lock().write_all(text.as_bytes());
    ExitCode::from(code)
}
