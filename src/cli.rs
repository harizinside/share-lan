//! Command line parsing.

use clap::Parser;

use crate::fmt::parse_size;
use crate::state::Config;

/// Share files over a single network. Drag a file/folder into the terminal to paste its path.
#[derive(Parser, Debug, Clone)]
#[command(
    name = "sharelan",
    version,
    about = "Share files over a single network. Drag a file/folder into the terminal to paste its path.",
    long_about = None,
    after_help = "examples:\n  \
sharelan                             # start empty, add paths later\n  \
sharelan ~/Desktop/video.mp4\n  \
sharelan ~/Documents ~/Vacation\\ Photos/ report.pdf\n  \
sharelan . --read-only --code 1234\n  \
sharelan update                      # update this install to the latest GitHub release\n  \
sharelan ./update                    # share a folder literally named 'update'\n\n\
While the server is running, drag a file/folder into the terminal + Enter to add it.\n\
Type ? there to see the other commands (ls, rm, qr, q)."
)]
pub struct Args {
    /// files/folders to share (optional; use '.' for the current folder)
    #[arg(value_name = "paths")]
    pub paths: Vec<String>,

    /// port (default 8000, hops to the next free one)
    #[arg(long, default_value_t = 8000)]
    pub port: u16,

    /// bind address (default 0.0.0.0)
    #[arg(long, default_value = "0.0.0.0")]
    pub host: String,

    /// force the address shown in the QR code
    #[arg(long)]
    pub ip: Option<String>,

    /// use this access code instead of a random one
    #[arg(long)]
    pub code: Option<String>,

    /// random code length (default 4)
    #[arg(long, default_value_t = 4)]
    pub code_len: usize,

    /// per-upload size limit, e.g. 2G
    #[arg(long, value_parser = parse_size, default_value_t = 0)]
    pub max_upload: u64,

    /// disable uploads
    #[arg(long)]
    pub read_only: bool,

    /// include hidden files/folders
    #[arg(long)]
    pub hidden: bool,

    /// don't print the QR code in the terminal
    #[arg(long)]
    pub no_qr: bool,

    /// folders under this size get a resumable ZIP (default 20G)
    #[arg(long, value_parser = parse_size, default_value_t = 20 << 30)]
    pub zip_resume_limit: u64,

    /// don't prevent the Mac from sleeping
    #[arg(long)]
    pub no_caffeinate: bool,
}

impl Args {
    pub fn config(&self) -> Config {
        Config {
            paths: self.paths.clone(),
            port: self.port,
            host: self.host.clone(),
            ip: self.ip.clone(),
            code: self.code.clone(),
            code_len: self.code_len,
            max_upload: self.max_upload,
            read_only: self.read_only,
            hidden: self.hidden,
            no_qr: self.no_qr,
            zip_resume_limit: self.zip_resume_limit,
            no_caffeinate: self.no_caffeinate,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_args_shares_nothing() {
        let args = Args::parse_from(["sharelan"]);
        assert!(args.paths.is_empty());
        assert_eq!(args.port, 8000);
        assert_eq!(args.code_len, 4);
        assert_eq!(args.zip_resume_limit, 20 << 30);
    }

    #[test]
    fn flags_are_parsed() {
        let args = Args::parse_from([
            "sharelan",
            "some/path",
            "--port",
            "9000",
            "--read-only",
            "--code",
            "1234",
            "--max-upload",
            "2G",
            "--zip-resume-limit",
            "1K",
        ]);
        assert_eq!(args.paths, vec!["some/path".to_string()]);
        assert_eq!(args.port, 9000);
        assert!(args.read_only);
        assert_eq!(args.code.as_deref(), Some("1234"));
        assert_eq!(args.max_upload, 2 << 30);
        assert_eq!(args.zip_resume_limit, 1024);
    }
}
