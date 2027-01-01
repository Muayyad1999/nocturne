//! `nocturne-server [serve]`: run until told to stop.

use std::io::IsTerminal;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::Context;
use nocturne_server::{
    ServerOptions, Tls, check_exposure, data_dir, instance, tls, token, vault_password,
};
use nocturne_suite::AppConfig;
use tracing_subscriber::EnvFilter;

use super::browser::Launcher;
use super::signals::Signals;
use super::{NOT_DELIVERED, ServeArgs, fail, print_line, resolve_data_dir};

/// Background work the application could not stop by itself gets this long
/// before the process exits anyway.
const RUNTIME_SHUTDOWN: Duration = Duration::from_secs(2);

pub(super) fn run(args: ServeArgs) -> ExitCode {
    if let Err(err) = init_logging(&args.log_level) {
        eprintln!("error: {err:#}");
        return ExitCode::from(NOT_DELIVERED);
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            return fail(&anyhow::Error::new(err).context("could not start the async runtime"));
        }
    };
    let outcome = runtime.block_on(serve(args));
    runtime.shutdown_timeout(RUNTIME_SHUTDOWN);
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => fail(&err),
    }
}

/// Logs go to standard error; standard output carries only the link.
fn init_logging(level: &str) -> anyhow::Result<()> {
    let filter = EnvFilter::try_new(level).with_context(|| {
        format!("`{level}` is not a log level; use error, warn, info, debug or trace")
    })?;
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .try_init()
        .map_err(|err| anyhow::anyhow!("could not set up logging: {err}"))
}

async fn serve(args: ServeArgs) -> anyhow::Result<()> {
    let bind = args.bind_address()?;
    let data_dir = resolve_data_dir(args.data_dir)?;
    data_dir::ensure(&data_dir)?;

    // Before anything is announced: a stop request must never hit the default handler.
    let mut signals = Signals::install().context("could not listen for stop requests")?;

    let supplied_token = args.token.filter(|token| !token.is_empty());
    let tls_files = match (args.tls_cert, args.tls_key) {
        (Some(cert), Some(key)) => Some(Tls::Files { cert, key }),
        _ => None,
    };
    let self_signed = tls_files.is_none() && args.tls_self_signed;
    // Refuse a dangerous configuration before the database is even opened.
    check_exposure(
        bind,
        tls_files.is_some() || self_signed,
        args.allow_insecure_http,
    )?;
    if let Some(token) = &supplied_token {
        token::validate(token).context("the access token cannot be used")?;
    }
    // A password lying open is such a configuration too, and whoever wrote
    // the command line is still there to read why.
    let vault_password = args
        .vault_password_file
        .as_deref()
        .map(vault_password::Password::read)
        .transpose()?;

    // `remote_users`: whoever calls this server may sit anywhere (a loopback
    // port is one SSH tunnel away from the network), so the application
    // withholds what only makes sense at the machine itself.
    //
    // Starting it takes the data directory's lock, and the token file and
    // the self-signed pair live in that directory too: they are read and
    // made only once the lock is held. A second start on a directory in use
    // then fails before it touches either — it used to replace the running
    // server's certificate first, which that server then took up at its
    // next restart under a fingerprint nobody had trusted.
    let app = nocturne_suite::start(AppConfig::at(&data_dir).remote_users())
        .context("could not start Nocturne")?;
    // Before the address is printed: whoever waits for that line finds the
    // vault open.
    if let Some(password) = vault_password {
        password.unlock(&app).await;
    }
    let prepared = (|| -> anyhow::Result<ServerOptions> {
        let token = match supplied_token.clone() {
            Some(token) => token,
            None => token::load_or_create(&data_dir)?,
        };
        let tls = if self_signed {
            let certificate = tls::self_signed(&data_dir, bind.ip())?;
            // Not a log line: it must be visible whatever the log level is.
            eprintln!(
                "TLS certificate ({}) SHA-256 fingerprint: {}",
                if certificate.created {
                    "self-signed, newly created"
                } else {
                    "self-signed"
                },
                certificate.fingerprint
            );
            Some(certificate.into())
        } else {
            tls_files
        };
        let options = ServerOptions {
            bind,
            token,
            tls,
            allow_insecure_http: args.allow_insecure_http,
            ui_dir: args.ui_dir,
        };
        options.validate()?;
        Ok(options)
    })();
    let options = match prepared {
        Ok(options) => options,
        Err(err) => {
            app.shutdown();
            return Err(err);
        }
    };
    let serves_built_in_ui = options.ui_dir.is_none();
    let server = match nocturne_server::serve(app.clone(), options).await {
        Ok(server) => server,
        Err(err) => {
            app.shutdown();
            return Err(err);
        }
    };
    let _instance = instance::publish(&data_dir, &server.base_url())?;
    // A token the operator supplied is one they have already, and under a
    // service manager standard output is a log anybody allowed to read the
    // journal can read: the line then carries the address alone.
    let link = match supplied_token {
        Some(_) => server.base_url(),
        None => server.url(),
    };
    print_line(&format!("Nocturne is listening on {link}"));

    if serves_built_in_ui && !nocturne_server::ui_is_embedded() {
        tracing::warn!(
            "this binary was built without the web UI and serves a placeholder page; build the \
             UI with `pnpm --dir ui build` and compile nocturne-server again (the API works)"
        );
    }
    let _launcher = args
        .open
        .then(|| Launcher::open(&data_dir, &server.url()))
        .flatten();

    let signal = signals.wait().await;
    tracing::info!(signal, "stopping");
    app.shutdown();
    tokio::select! {
        _ = server.shutdown() => {}
        signal = signals.wait() => tracing::warn!(signal, "asked twice: not waiting for requests to finish"),
    }
    Ok(())
}
