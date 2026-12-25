// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Exports sessions and checks the packages, which needs neither the daemon nor
//! anything that is on the disk.

use std::{
    fs::{OpenOptions, remove_file},
    io::{self, Write as _},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

use interpres_client::{ApiError, Client, ErrorCode, SessionState};
use interpres_common::{
    package,
    report::{self, Section},
};
use serde_json::json;

use crate::output::Report;

const NOTICE: &str = "This session can contain firmware, passwords, serial numbers, Bluetooth \
                      traffic and other data of the client. Interpres does not remove anything. Check it before you \
                      share it.";

pub async fn export(
    client: &Client,
    id: Option<&str>,
    output: Option<&Path>,
) -> Result<Report, ApiError> {
    let sessions = client.sessions().await?;
    let session = match id {
        Some(id) => sessions.iter().find(|session| session.id == id),
        None => sessions
            .iter()
            .find(|session| session.state != SessionState::Open),
    };
    let session = session.ok_or_else(|| {
        let action = "List them with `interpres-cli session list`.";
        ApiError::new(ErrorCode::Internal, "There is no such session", action)
    })?;
    let path = output.map_or_else(
        || PathBuf::from(format!("interpres-{}.tar.zst", session.id)),
        Path::to_path_buf,
    );
    eprintln!("notice: {NOTICE}");
    // It belongs to the user, who is the only one that can read it.
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .map_err(|error| {
            let action = "Choose another place with `--output`. An existing file is not replaced.";
            file_error(&path, &error, action)
        })?;
    let exported = match client.export_session(&session.id, file.into()).await {
        Ok(exported) => exported,
        Err(error) => {
            // This program created it, and it is not complete.
            let _ = remove_file(&path);
            return Err(error);
        }
    };
    Ok(Report::Live {
        json: json!({
            "session": session.id,
            "file": path,
            "size": exported.size,
            "sha256": exported.hash,
        }),
        text: format!(
            "{} has session {}, with {} bytes.\nSHA-256: {}\nSend this number by another way, so \
             that whoever receives the file can check that it did not change.\n",
            path.display(),
            session.id,
            exported.size,
            exported.hash
        ),
    })
}

fn file_error(path: &Path, error: &io::Error, action: &str) -> ApiError {
    let message = format!("{}: {error}", path.display());
    let mut result = ApiError::new(ErrorCode::Internal, message, action);
    result.errno = error.raw_os_error();
    result
}

/// What `session report` receives.
#[derive(Debug, clap::Args)]
pub struct ReportArguments {
    /// A file from `session export`, or the identifier of a session.
    session: String,
    /// Where to write it. By default, `report-ID.html` in this directory.
    #[arg(long, short)]
    output: Option<PathBuf>,
    /// Language of the report.
    #[arg(long, value_enum, default_value_t)]
    language: Language,
    /// Who did the work.
    #[arg(long, default_value = "")]
    technician: String,
    /// For whom.
    #[arg(long, default_value = "")]
    client: String,
    /// What was examined.
    #[arg(long, default_value = "")]
    equipment: String,
    /// Conclusions of the technician. `#12` leads to that record.
    #[arg(long, default_value = "")]
    comments: String,
    /// Leave a part out, which the report says. It can be repeated.
    #[arg(long, value_parser = section)]
    exclude: Vec<Section>,
}

impl ReportArguments {
    pub fn session(&self) -> &str {
        &self.session
    }
}

#[derive(Clone, Copy, Debug, Default, clap::ValueEnum)]
enum Language {
    #[default]
    En,
    Es,
}

fn section(name: &str) -> Result<Section, String> {
    let found = Section::ALL
        .into_iter()
        .find(|section| section.id() == name);
    found.ok_or_else(|| format!("choose one of {}", Section::ALL.map(Section::id).join(", ")))
}

/// Whether the report is about a file, which needs no daemon.
pub fn is_file(arguments: &ReportArguments) -> bool {
    Path::new(&arguments.session).is_file()
}

/// Exports the session to a temporary file and writes its report.
pub async fn report_session(
    client: &Client,
    arguments: &ReportArguments,
) -> Result<Report, ApiError> {
    let name = format!("interpres-report-{}.tmp", std::process::id());
    let path = std::env::temp_dir().join(name);
    let action = "Check the space and the permissions of the temporary directory.";
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .map_err(|error| file_error(&path, &error, action))?;
    let exported = client.export_session(&arguments.session, file.into()).await;
    let result = exported.and_then(|_| report(&path, arguments));
    let _ = remove_file(&path);
    result
}

/// Writes the report of an exported session.
pub fn report(package: &Path, arguments: &ReportArguments) -> Result<Report, ApiError> {
    let options = report::Options {
        language: match arguments.language {
            Language::En => report::Language::English,
            Language::Es => report::Language::Spanish,
        },
        technician: arguments.technician.clone(),
        client: arguments.client.clone(),
        equipment: arguments.equipment.clone(),
        comments: arguments.comments.clone(),
        excluded: arguments.exclude.iter().copied().collect(),
    };
    let action = "Export the session again, and use that file.";
    let html =
        report::generate(package, &options).map_err(|error| file_error(package, &error, action))?;
    let path = arguments.output.clone().unwrap_or_else(|| {
        let name = Path::new(&arguments.session)
            .file_name()
            .unwrap_or_default();
        let name = name.to_string_lossy();
        let id = name.trim_start_matches("interpres-");
        PathBuf::from(format!("report-{}.html", id.trim_end_matches(".tar.zst")))
    });
    let action = "Choose another place with `--output`. An existing file is not replaced.";
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut file| file.write_all(html.as_bytes()))
        .map_err(|error| file_error(&path, &error, action))?;
    Ok(Report::Live {
        json: json!({ "file": path, "size": html.len() }),
        text: format!(
            "{} has the report. Read it before you send it: it can have data of the client.\n\
             Open it with a browser, which can also print it or save it as PDF.\n",
            path.display()
        ),
    })
}

pub fn verify(path: &Path) -> Result<Report, ApiError> {
    let checked = package::verify(path).map_err(|error| {
        let action = "Nothing was extracted. Ask for the file again.";
        file_error(path, &error, action)
    })?;
    if !checked.problems.is_empty() {
        let message = format!("The package was altered: {}", checked.problems.join("; "));
        let action = "Do not trust its content. Ask for the file again.";
        return Err(ApiError::new(ErrorCode::Internal, message, action));
    }
    Ok(Report::Live {
        json: json!({
            "session": checked.session,
            "files": checked.files,
            "sha256": checked.hash,
        }),
        text: format!(
            "The {} files of session {} are as they were exported.\nSHA-256: {}\nThis proves \
             the integrity of the file, not who made it. Compare the number with the one that \
             you received by another way.\n",
            checked.files.len(),
            checked.session,
            checked.hash
        ),
    })
}
