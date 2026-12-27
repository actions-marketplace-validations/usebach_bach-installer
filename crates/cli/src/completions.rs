//! `bach completions <shell>`: the script that lets a shell complete bach's
//! commands and options with Tab. It is printed, never installed: where it goes
//! depends on the shell, and the docs say where.

use anyhow::{bail, Result};
use clap::CommandFactory;
use clap_complete::Shell;

use crate::{output, Cli};

pub fn command(shell: Shell) -> Result<()> {
    if output::json() {
        bail!("completions prints a shell script, so it has no --json result");
    }
    clap_complete::generate(shell, &mut Cli::command(), "bach", &mut std::io::stdout());
    Ok(())
}
