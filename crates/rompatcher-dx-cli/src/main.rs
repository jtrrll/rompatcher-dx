//! The rompatcher-dx command-line interface.

#![forbid(unsafe_code)]

use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};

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
        after_help = "The patched ROM is written to stdout"
    )]
    Apply(ApplyArgs),
    #[command(
        about = "Create a patch from an unpatched ROM and a patched ROM",
        after_help = "The patch is written to stdout"
    )]
    Create(CreateArgs),
}

#[derive(Debug, Args)]
struct ApplyArgs {
    #[arg(help = "File containing the unpatched ROM")]
    unpatched_rom: PathBuf,
    #[arg(required = true, help = "Patch files to apply in order")]
    patches: Vec<PathBuf>,
}

#[derive(Debug, Args)]
struct CreateArgs {
    #[arg(help = "File containing the unpatched ROM")]
    unpatched_rom: PathBuf,
    #[arg(help = "File containing the patched ROM")]
    patched_rom: PathBuf,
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
            Self::Apply(_) | Self::Create(_) => Err("not implemented".to_owned()),
        }
    }
}

fn main() -> ExitCode {
    let command = Cli::parse().command;
    let Err(message) = command.run() else {
        return ExitCode::SUCCESS;
    };
    let _ignored = writeln!(io::stderr(), "rompatcher-dx {}: {message}", command.name());
    ExitCode::FAILURE
}
