#[cfg(not(any(target_os = "linux", target_os = "macos")))]
compile_error!("claw-sheet-music supports Linux and macOS");

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicU64, Ordering};

const USAGE: &str = "\
Usage: claw-sheet-music FILE.ly [--out DIR] [--png]

Engrave to PDF in DIR (default: current directory).
--png also renders page images with LilyPond's Cairo backend.
LILYPOND selects the engraver executable (default: lilypond on PATH).";

struct Options {
    source: PathBuf,
    out: PathBuf,
    png: bool,
}

fn parse_args() -> Result<Option<Options>, String> {
    let mut args = env::args_os().skip(1);
    let mut source = None;
    let mut out = PathBuf::from(".");
    let mut png = false;
    let mut positional = false;

    while let Some(arg) = args.next() {
        if !positional {
            match arg.to_str() {
                Some("-h" | "--help") => return Ok(None),
                Some("--") => {
                    positional = true;
                    continue;
                }
                Some("--out") => {
                    out = args.next().ok_or("--out needs a directory")?.into();
                    continue;
                }
                Some("--png") => {
                    png = true;
                    continue;
                }
                Some(flag) if flag.starts_with('-') => {
                    return Err(format!("unknown option: {flag}"));
                }
                _ => {}
            }
        }
        if source.replace(PathBuf::from(arg)).is_some() {
            return Err("expected one source file".into());
        }
    }

    Ok(Some(Options {
        source: source.ok_or("missing FILE.ly")?,
        out,
        png,
    }))
}

struct StagingDirectory(PathBuf);

impl StagingDirectory {
    fn create(parent: &std::path::Path) -> io::Result<Self> {
        use std::os::unix::fs::DirBuilderExt;

        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let serial = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(".claw-sheet-{}-{serial}", std::process::id()));
            match fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for StagingDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn engrave(options: Options) -> Result<(), Box<dyn std::error::Error>> {
    let source = options.source.canonicalize()?;
    if !source.is_file() {
        return Err(format!("expected a score file: {}", source.display()).into());
    }
    let mut stem = source.file_name().ok_or("missing score filename")?;
    if matches!(
        source.extension().and_then(OsStr::to_str),
        Some("ly" | "LY")
    ) {
        stem = source.file_stem().ok_or("missing score name")?;
    }

    fs::create_dir_all(&options.out)?;
    let out = options.out.canonicalize()?;
    let staging = StagingDirectory::create(&out)?;
    let mut program = Command::new(
        env::var_os("LILYPOND")
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| OsString::from("lilypond")),
    );
    if options.png {
        program.args(["-dbackend=cairo", "-dresolution=150", "--png"]);
    }
    let status = program
        .arg("--pdf")
        .arg("-o")
        .arg(staging.0.join(stem))
        .arg(&source)
        .status()
        .map_err(|error| {
            if error.kind() == ErrorKind::NotFound {
                io::Error::new(
                    ErrorKind::NotFound,
                    "LilyPond executable not found. Set LILYPOND to the local build executable.",
                )
            } else {
                error
            }
        })?;
    if !status.success() {
        return Err(format!("LilyPond failed ({status})").into());
    }

    let mut pdf = stem.to_os_string();
    pdf.push(".pdf");
    if !staging.0.join(&pdf).is_file() {
        return Err("LilyPond did not produce the expected PDF".into());
    }

    let mut files = fs::read_dir(&staging.0)?.collect::<io::Result<Vec<_>>>()?;
    files.sort_by_key(|entry| entry.file_name());
    if options.png
        && !files.iter().any(|entry| {
            entry.path().extension() == Some(OsStr::new("png")) && entry.path().is_file()
        })
    {
        return Err("LilyPond did not produce PNG pages. Check that Cairo is enabled.".into());
    }
    for file in files {
        if file.file_name() != pdf && file.file_type()?.is_file() {
            fs::rename(file.path(), out.join(file.file_name()))?;
        }
    }

    let output = out.join(&pdf);
    fs::rename(staging.0.join(&pdf), &output)?;
    println!("wrote {}", output.display());
    Ok(())
}

fn main() -> ExitCode {
    match parse_args() {
        Ok(Some(options)) => match engrave(options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("claw-sheet-music: {error}");
                ExitCode::FAILURE
            }
        },
        Ok(None) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("claw-sheet-music: {error}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
