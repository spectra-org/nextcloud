use std::sync::Arc;

use spectra_nextcloud::account::Notifier;
use spectra_nextcloud::engine::cmd::Nextcloudcmd;
use spectra_nextcloud::service::{self, Dirs, notify};
use spectra_nextcloud::{cli, http};

const USAGE: &str = "\
spectra-nextcloud: Nextcloud folder sync (nextcloudcmd) and your shared Nextcloud account

  serve                         the service (the home-manager unit runs it)
  status [--json]               the account and every folder pair
  folders                       the folder pairs
  watch                         the state as it changes (JSON lines)
  sync [folder]                 a run now (all, or one pair)
  pause [folder] | resume [folder]
  add <remote> [local]          sync a server folder (local: ~/Nextcloud/<name>)
  remove <folder>               stop syncing a pair added here (the files stay)
  log <folder>                  its last run's log (the last 200 lines)
  skip <folder> <path>          stop syncing a subfolder (its copy here goes to the trash;
                                files changed here stay) or leave out a file the server
                                can't deliver; <path> relative to the pair or a server path
  unskip <folder> <path>        sync it again (a folder downloads on the next run)
  login [server] [--this-app-only]
                                sign in (opens your server's page in the browser)
  logout                        sign out everywhere (revokes the app password)
  app [open|toggle|close|quit] [--page folders|accounts]
                                the window (on that page)
  quit                          stop the service

<folder> is its local path or name; `-` or none: every pair.";

fn serve() -> anyhow::Result<()> {
    let program = std::env::var_os("SPECTRA_NEXTCLOUDCMD")
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "nextcloudcmd".into());
    let notifier: Arc<dyn Notifier> = Arc::new(notify::Desktop {
        open: Arc::new(notify::open_window),
    });
    spectra_rt::block_on(service::serve(service::Opts {
        socket: cli::socket()?,
        dirs: Dirs::from_env()?,
        config: None,
        engine: Arc::new(Nextcloudcmd {
            program: program.into(),
        }),
        http: http::system_transport(),
        secrets: Arc::new(spectra_secret::Keyring::session("Spectra Nextcloud")),
        notifier,
        poll: spectra_accounts::flow::login_v2::POLL_EVERY,
    }))
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        println!("{USAGE}");
        return Ok(());
    };
    let r = match cmd {
        "help" | "-h" | "--help" => {
            println!("{USAGE}");
            Ok(())
        }
        "serve" => serve(),
        "app" => cli::app::run(&args[1..]),
        _ => spectra_rt::block_on(cli::run(cmd, &args[1..])),
    };
    if let Err(e) = r {
        eprintln!("spectra-nextcloud: {e:#}");
        std::process::exit(1);
    }
    Ok(())
}
