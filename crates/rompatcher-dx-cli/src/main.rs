//! The rompatcher-dx command-line interface.

#![forbid(unsafe_code)]

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use rompatcher_dx::{ips, ups};

#[derive(Debug, Parser)]
#[command(
    name = "rompatcher-dx",
    version,
    about = "A ROM patching library and CLI",
    arg_required_else_help = true
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    #[command(
        about = "Apply one or more patches to a ROM",
        after_help = "The target ROM is written to stdout"
    )]
    Apply(ApplyArgs),
    #[command(
        about = "Create a patch from a source ROM and a target ROM",
        after_help = "The patch is written to stdout"
    )]
    Create(CreateArgs),
}

#[derive(Debug, Args)]
struct ApplyArgs {
    #[arg(
        short,
        long,
        value_enum,
        help = "Patch format (auto-detected from magic bytes if omitted)"
    )]
    format: Option<Format>,
    #[arg(help = "File containing the source ROM")]
    source_rom: PathBuf,
    #[arg(required = true, help = "Patch files to apply in order")]
    patches: Vec<PathBuf>,
}

#[derive(Debug, Args)]
struct CreateArgs {
    #[arg(
        short,
        long,
        value_enum,
        default_value_t = Format::Ips,
        help = "Patch format to create"
    )]
    format: Format,
    #[arg(help = "File containing the source ROM")]
    source_rom: PathBuf,
    #[arg(help = "File containing the target ROM")]
    target_rom: PathBuf,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum Format {
    Ips,
    Ups,
}

impl Format {
    fn apply(self, source: &[u8], patch_bytes: &[u8]) -> Result<Vec<u8>, String> {
        match self {
            Self::Ips => {
                let patch = ips::decode(patch_bytes).map_err(|err| err.to_string())?;
                ips::apply(source, &patch).map_err(|err| err.to_string())
            }
            Self::Ups => {
                let patch = ups::decode(patch_bytes).map_err(|err| err.to_string())?;
                ups::apply(source, &patch).map_err(|err| err.to_string())
            }
        }
    }

    fn create(self, source: &[u8], target: &[u8]) -> Result<Vec<u8>, String> {
        match self {
            Self::Ips => ips::create(source, target).map_err(|err| err.to_string()),
            Self::Ups => ups::create(source, target).map_err(|err| err.to_string()),
        }
    }

    fn detect(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(&ips::MAGIC_HEADER) {
            Some(Self::Ips)
        } else if bytes.starts_with(&ups::MAGIC_HEADER) {
            Some(Self::Ups)
        } else {
            None
        }
    }
}

impl Command {
    const fn name(&self) -> &'static str {
        match self {
            Self::Apply(_) => "apply",
            Self::Create(_) => "create",
        }
    }

    fn run(&self) -> Result<(), String> {
        match self {
            Self::Apply(args) => run_apply(args),
            Self::Create(args) => run_create(args),
        }
    }
}

fn run_apply(args: &ApplyArgs) -> Result<(), String> {
    let source = read_file(&args.source_rom)?;
    let target =
        args.patches
            .iter()
            .try_fold(source, |rom, patch_path| -> Result<Vec<u8>, String> {
                let patch_bytes = read_file(patch_path)?;
                let format = match args.format {
                    Some(explicit) => explicit,
                    None => Format::detect(&patch_bytes).ok_or_else(|| {
                        format!("unrecognized patch format in '{}'", patch_path.display())
                    })?,
                };
                format
                    .apply(&rom, &patch_bytes)
                    .map_err(|err| format!("failed to apply '{}': {err}", patch_path.display()))
            })?;
    write_stdout(&target)
}

fn run_create(args: &CreateArgs) -> Result<(), String> {
    let source = read_file(&args.source_rom)?;
    let target = read_file(&args.target_rom)?;
    let patch = args
        .format
        .create(&source, &target)
        .map_err(|err| format!("failed to create patch: {err}"))?;
    write_stdout(&patch)
}

fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|err| format!("failed to read '{}': {err}", path.display()))
}

fn write_stdout(bytes: &[u8]) -> Result<(), String> {
    let mut stdout = io::stdout().lock();
    stdout
        .write_all(bytes)
        .map_err(|err| format!("failed to write stdout: {err}"))
}

fn main() -> ExitCode {
    let command = Cli::parse().command;
    let Err(message) = command.run() else {
        return ExitCode::SUCCESS;
    };
    let _ignored = writeln!(io::stderr(), "rompatcher-dx {}: {message}", command.name());
    ExitCode::FAILURE
}
