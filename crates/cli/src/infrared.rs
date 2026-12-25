// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `ir` commands.

use std::{
    fs::{self, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
};

use clap::Subcommand;
use interpres_client::{ApiError, Client, ErrorCode, IrCode};
use interpres_common::infrared;

use crate::{agent::Agent, notice, output::Report};

#[derive(Subcommand)]
pub enum Ir {
    /// Say whether the device receives, sends or both.
    Show {
        /// Bus from `bridges`, such as `mceusb-0001/ir`.
        bus: String,
    },
    /// Wait for one button of a remote control and save its code.
    Record {
        /// Bus from `bridges`, such as `mceusb-0001/ir`.
        bus: String,
        /// New file for the code. `ir-ctl` can also read it.
        file: PathBuf,
        /// Seconds to wait, up to 30.
        #[arg(long, default_value = "10", value_parser = clap::value_parser!(u32).range(1..=30))]
        seconds: u32,
    },
    /// Send a saved code once, after a confirmation.
    Send {
        /// Bus from `bridges`, such as `mceusb-0001/ir`.
        bus: String,
        /// A file from `ir record` or from `ir-ctl`.
        file: PathBuf,
    },
}

fn failed(path: &Path, error: &dyn std::fmt::Display, action: &str) -> ApiError {
    let message = format!("{}: {error}", path.display());
    ApiError::new(ErrorCode::Unsupported, message, action)
}

fn read(path: &Path) -> Result<IrCode, ApiError> {
    let action = "Nothing was sent. Use a file from `ir record`.";
    let size = fs::metadata(path).map_err(|error| failed(path, &error, action))?;
    if size.len() > infrared::MAX_FILE {
        return Err(failed(path, &"it is too large for a code", action));
    }
    let text = fs::read_to_string(path).map_err(|error| failed(path, &error, action))?;
    infrared::read(&text).map_err(|error| failed(path, &error, action))
}

pub async fn execute(client: &Client, command: &Ir) -> Result<Report, ApiError> {
    match command {
        Ir::Show { bus } => {
            notice::acquire(client, bus).await?;
            Ok(Report::IrDevice(client.ir_describe(bus).await?))
        }
        Ir::Record { bus, file, seconds } => {
            // Before anybody presses a button.
            let action = "Nothing was recorded. Choose another file.";
            let new = OpenOptions::new().write(true).create_new(true).open(file);
            let mut new = new.map_err(|error| failed(file, &error, action))?;
            let record = async {
                notice::acquire(client, bus).await?;
                eprintln!("Press a button of the remote control, only for a moment.");
                client.ir_record(bus, *seconds).await
            };
            let code = match record.await {
                Ok(code) => code,
                Err(error) => {
                    // It is the empty one that was made above.
                    let _ = fs::remove_file(file);
                    return Err(error);
                }
            };
            new.write_all(infrared::write(&code).as_bytes())
                .and_then(|()| new.sync_all())
                .map_err(|error| {
                    failed(file, &error, "The session has the code. Check the space.")
                })?;
            let file = file.display().to_string();
            Ok(Report::IrCode { code, file })
        }
        Ir::Send { bus, file } => {
            let code = read(file)?;
            notice::acquire(client, bus).await?;
            let _agent = Agent::start();
            client.ir_send(bus, &code).await?;
            Ok(Report::IrSent)
        }
    }
}
