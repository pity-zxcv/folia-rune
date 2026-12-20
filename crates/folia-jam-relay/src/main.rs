use std::net::SocketAddr;

fn main() {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).init();
    // Default to loopback: a public relay must opt into a wildcard bind
    // (`--bind 0.0.0.0:8787`) and should sit behind a TLS reverse proxy.
    let mut bind = SocketAddr::from(([127, 0, 0, 1], 8787));
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bind" => {
                let Some(value) = args.next() else {
                    tracing::error!("--bind needs an address such as 127.0.0.1:8787");
                    std::process::exit(2);
                };
                match value.parse() {
                    Ok(address) => bind = address,
                    Err(error) => {
                        tracing::error!(%value, %error, "invalid --bind address");
                        std::process::exit(2);
                    }
                }
            }
            "--help" | "-h" => {
                tracing::info!("usage: folia-jam-relay [--bind 127.0.0.1:8787]");
                return;
            }
            unknown => {
                tracing::error!(%unknown, "unknown argument; usage: folia-jam-relay [--bind 127.0.0.1:8787]");
                std::process::exit(2);
            }
        }
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(%error, "could not start the relay runtime");
            std::process::exit(1);
        }
    };
    let result = runtime.block_on(folia_jam_relay::serve(bind));
    if let Err(error) = result {
        tracing::error!(%error, "jam relay stopped");
        std::process::exit(1);
    }
}
