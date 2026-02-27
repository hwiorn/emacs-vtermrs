#![allow(dead_code)]

use anyhow::Result;
use portable_pty::{Child, CommandBuilder, NativePtySystem, PtyPair, PtySize, PtySystem};
use std::io::{Read, Write};

pub struct Pty {
    pair: PtyPair,
    child: Box<dyn Child + Send + Sync>,
}

impl Pty {
    pub fn spawn(cols: u16, rows: u16, cmd: &str, args: &[&str]) -> Result<Self> {
        Self::spawn_with_term(cols, rows, cmd, args, "xterm-256color")
    }

    pub fn spawn_with_term(
        cols: u16,
        rows: u16,
        cmd: &str,
        args: &[&str],
        term_name: &str,
    ) -> Result<Self> {
        let pty_system = NativePtySystem::default();

        let pair = pty_system.openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;

        let mut cmd_builder = CommandBuilder::new(cmd);
        cmd_builder.args(args);

        cmd_builder.env("TERM", term_name);

        let child = pair.slave.spawn_command(cmd_builder)?;

        Ok(Self { pair, child })
    }

    pub fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        self.pair.master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        Ok(())
    }

    /// Take the writer from the PTY master (to send input to the shell)
    pub fn take_writer(&mut self) -> Result<Box<dyn Write + Send>> {
        self.pair
            .master
            .take_writer()
            .map_err(|e| anyhow::anyhow!(e))
    }

    /// Get a reader from the PTY master (to read output from the shell)
    pub fn try_clone_reader(&self) -> Result<Box<dyn Read + Send>> {
        self.pair
            .master
            .try_clone_reader()
            .map_err(|e| anyhow::anyhow!(e))
    }
}
