//! Host-only dispatcher. Upstream commands own all protocol and format handling.
mod board_adt;
mod handoff;
mod kernel;
mod memory;
#[cfg(test)]
mod mtu3;
mod pram;
use clap::{Parser, Subcommand, ValueEnum};
use std::{
    ffi::OsString,
    process::{Command, ExitCode},
};

#[derive(Clone, Copy, ValueEnum)]
enum Boot {
    Native,
    Hosted,
}

#[derive(Parser)]
struct Cli {
    #[arg(long, value_enum, default_value = "native")]
    boot: Boot,
    /// Print the invocation without executing it.
    #[arg(long)]
    dry_run: bool,
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Args)]
struct Forward {
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    args: Vec<OsString>,
}

#[derive(Subcommand)]
enum Action {
    /// Extract primary XNU panic text from a local 1 MiB PRAM capture.
    Pram { path: std::path::PathBuf },
    /// Check the linked MT6853 development kernel and console symbols.
    KernelCheck { path: std::path::PathBuf },
    /// Audit local cannong recovery evidence without selecting load addresses.
    Memory { evidence: std::path::PathBuf },
    /// Validate a complete local LK-to-XNU handoff report without approving a boot.
    HandoffCheck {
        report: std::path::PathBuf,
        /// Sanitized capture whose SHA-256 is recorded in the report.
        #[arg(long, value_name = "SANITIZED_CAPTURE")]
        capture: std::path::PathBuf,
    },
    /// Add the gated MT6853 peripheral nodes to an existing Apple device tree.
    AdtAddPeripherals {
        input: std::path::PathBuf,
        output: std::path::PathBuf,
    },
    /// Pass capture or decode arguments to the selected backend.
    BootLog(Forward),
    /// Follow the native USB console or read hosted logs.
    Log {
        #[arg(long)]
        follow: bool,
    },
    /// Symbolize an already captured panic with oneios-tool sym kernel.
    Panic {
        /// Retrieve logs first, then symbolize the most recent available panic.
        #[arg(long)]
        fetch: bool,
        #[command(flatten)]
        symbols: Forward,
    },
    /// Forward native USB control arguments.
    Ctl(Forward),
    /// Forward adb management arguments to oneios-tool.
    Phone(Forward),
}

fn route(cli: Cli) -> Result<Command, &'static str> {
    use Action::*;
    use Boot::*;
    let mut cmd = Command::new(match (cli.boot, &cli.action) {
        (Native, BootLog(_) | Ctl(_)) => "op10tool",
        _ => "oneios-tool",
    });
    match (cli.boot, cli.action) {
        (_, Pram { .. }) => return Err("PRAM decoding is local"),
        (_, KernelCheck { .. }) => return Err("kernel check is local"),
        (_, Memory { .. }) => return Err("memory audit is local"),
        (_, HandoffCheck { .. }) => return Err("handoff report check is local"),
        (Native, BootLog(f)) => cmd.arg("bootlog").args(f.args),
        (Hosted, BootLog(f)) => cmd.args(["phone", "log"]).args(f.args),
        (Native, Ctl(f)) => cmd.arg("ctl").args(f.args),
        (Hosted, Ctl(_)) => return Err("ctl requires a native USB command server"),
        (_, Phone(f)) => cmd.arg("phone").args(f.args),
        (_, Panic { symbols: f, .. }) => cmd.args(["sym", "kernel"]).args(f.args),
        (Hosted, Log { follow }) => {
            cmd.args(["phone", "log"]);
            if follow {
                cmd.arg("--follow");
            }
            &mut cmd
        }
        (Native, Log { follow: true }) => {
            let root = std::env::var_os("IOSPLUS10_ROOT")
                .filter(|s| !s.is_empty())
                .ok_or("set IOSPLUS10_ROOT to a reviewed iOSPlus10 checkout")?;
            let path = std::path::PathBuf::from(root);
            if !path.is_absolute() {
                return Err("IOSPLUS10_ROOT must be absolute");
            }
            return Ok(Command::new(path.join("scripts/debug/usblog.sh")));
        }
        (Native, Log { follow: false }) => {
            return Err("use log --follow for USB or boot-log for capture")
        }
    };
    Ok(cmd)
}

fn latest_panic(dir: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let Some(id) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("bootlog-"))
            .and_then(|n| n.strip_suffix(".txt"))
            .and_then(|n| n.parse::<u64>().ok())
        else {
            continue;
        };
        if std::fs::read(&path)?
            .split(|b| *b == 10)
            .nth(1)
            .is_some_and(|line| line.starts_with(b"# end: PANIC:"))
        {
            found.push((id, path));
        }
    }
    found
        .into_iter()
        .max()
        .map(|(_, p)| p)
        .ok_or_else(|| std::io::Error::other("no panic in the captured boot slots"))
}

fn fetch_panic(boot: Boot, symbols: &Forward, preview: bool) -> std::io::Result<ExitCode> {
    let dir = tempfile::tempdir()?;
    let mut capture = match boot {
        Boot::Native => {
            let mut cmd = Command::new("op10tool");
            cmd.args(["bootlog", "--out"]).arg(dir.path());
            cmd
        }
        Boot::Hosted => {
            let mut cmd = Command::new("oneios-tool");
            cmd.args(["phone", "log", "--file", "xnuhost"]);
            cmd
        }
    };
    let mut sym = Command::new("oneios-tool");
    sym.args(["sym", "kernel"]).args(&symbols.args);
    if preview {
        println!("{capture:?} then {sym:?} <captured-log>");
        return Ok(ExitCode::SUCCESS);
    }
    let file = match boot {
        Boot::Native => {
            if !capture.status()?.success() {
                return Err(std::io::Error::other("boot log capture failed"));
            }
            latest_panic(dir.path())?
        }
        Boot::Hosted => {
            let p = dir.path().join("xnuhost.log");
            if !capture
                .stdout(std::fs::File::create(&p)?)
                .status()?
                .success()
            {
                return Err(std::io::Error::other("hosted session capture failed"));
            }
            p
        }
    };
    Ok(ExitCode::from(
        sym.arg(file).status()?.code().unwrap_or(1) as u8
    ))
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Action::Pram { path } = &cli.action {
        return pram::run(path);
    }
    if let Action::KernelCheck { path } = &cli.action {
        return kernel::run(path);
    }
    if let Action::Memory { evidence } = &cli.action {
        return memory::run(evidence);
    }
    if let Action::HandoffCheck { report, capture } = &cli.action {
        return handoff::run(report, capture);
    }
    if let Action::AdtAddPeripherals { input, output } = &cli.action {
        return board_adt::run(input, output);
    }
    let preview = cli.dry_run;
    if let Action::Panic {
        fetch: true,
        symbols,
    } = &cli.action
    {
        return fetch_panic(cli.boot, symbols, preview).unwrap_or_else(|e| {
            eprintln!("panic capture: {e}");
            ExitCode::FAILURE
        });
    }
    let mut cmd = match route(cli) {
        Ok(cmd) => cmd,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };
    if preview {
        println!("{cmd:?}");
        return ExitCode::SUCCESS;
    }
    match cmd.status() {
        Ok(status) => ExitCode::from(status.code().unwrap_or(1) as u8),
        Err(err) => {
            eprintln!("Cannot start {:?}: {err}", cmd.get_program());
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panic_order() {
        let dir = tempfile::tempdir().unwrap();
        assert!(latest_panic(dir.path()).is_err());
        for (i, state) in [(9, "PANIC:"), (10, "PANIC:"), (11, "clean")] {
            std::fs::write(
                dir.path().join(format!("bootlog-{i}.txt")),
                format!("# header\n# end: {state} test"),
            )
            .unwrap();
        }
        assert!(latest_panic(dir.path())
            .unwrap()
            .ends_with("bootlog-10.txt"));
    }

    #[test]
    fn dispatch() {
        for (input, expected) in [
            (
                "boot-log --file area.bin",
                "op10tool bootlog --file area.bin",
            ),
            ("ctl settime", "op10tool ctl settime"),
            (
                "--boot hosted log --follow",
                "oneios-tool phone log --follow",
            ),
            ("--boot hosted boot-log", "oneios-tool phone log"),
            ("phone image-check", "oneios-tool phone image-check"),
            ("panic file", "oneios-tool sym kernel file"),
        ] {
            let cmd = route(Cli::parse_from(
                ["test"].into_iter().chain(input.split_whitespace()),
            ))
            .unwrap();
            let args = std::iter::once(cmd.get_program()).chain(cmd.get_args());
            assert!(args.eq(expected.split_whitespace().map(std::ffi::OsStr::new)));
        }
        assert!(route(Cli::parse_from(["test", "--boot", "hosted", "ctl"])).is_err());
    }
}
