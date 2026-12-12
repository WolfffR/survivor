use std::env;
use std::process::ExitCode;

use survivor::{load_dirs, Battle, Status};

fn main() -> ExitCode {
    let mut contents: Vec<String> = Vec::new();
    let mut pick = None;
    let mut ticks: u32 = 600;
    let mut args = env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--content" => {
                if let Some(p) = args.next() {
                    contents.push(p);
                }
            }
            "--pick" => pick = args.next(),
            "--ticks" => {
                ticks = args.next().and_then(|s| s.parse().ok()).unwrap_or(600);
            }
            other => {
                eprintln!("неизвестный аргумент {other}");
                return ExitCode::from(2);
            }
        }
    }
    if contents.is_empty() {
        eprintln!("нужен --content <каталог json>, можно несколько раз");
        return ExitCode::from(2);
    }
    let refs: Vec<&std::path::Path> = contents.iter().map(|s| std::path::Path::new(s)).collect();
    let loaded = match load_dirs(&refs) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let mut battle = match Battle::new(loaded) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    match battle.run(ticks, pick.as_deref()) {
        Ok(Status::Done) | Ok(Status::NeedChoice) | Ok(Status::Timeout) | Ok(Status::Paused) => {
            for line in &battle.log {
                println!("{line}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            for line in &battle.log {
                println!("{line}");
            }
            eprintln!("{e}");
            ExitCode::from(3)
        }
    }
}
