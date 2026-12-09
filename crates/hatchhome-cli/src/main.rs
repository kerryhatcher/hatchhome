use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use hatchhome_core::{Envelope, Request, Response};
use std::{io, io::Write, path::PathBuf, time::Instant};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
};
use tracing::{Instrument as _, info_span, warn};

#[derive(Parser)]
#[command(
    name = "hatchhome",
    version,
    about = "Manage the local Zigbee controller"
)]
struct Args {
    #[arg(long, env = "HATCHHOME_SOCKET", default_value_os_t = hatchhome_core::client_socket())]
    socket: PathBuf,
    #[command(subcommand)]
    command: Commands,
}
#[derive(Subcommand)]
enum Commands {
    #[command(
        long_flag = "skill",
        about = "Run hatchhome-cli --skill to print the AI agent skill as Markdown"
    )]
    Skill,
    Status,
    Devices,
    Pair {
        #[arg(default_value_t = 120, value_parser = clap::value_parser!(u8).range(0..=254))]
        seconds: u8,
    },
    Set {
        target: String,
        #[arg(long, value_enum)]
        power: Option<Power>,
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=100))]
        brightness: Option<u8>,
        #[arg(long, value_enum)]
        color: Option<Color>,
    },
}
impl Commands {
    fn name(&self) -> &'static str {
        match self {
            Self::Skill => "skill",
            Self::Status => "status",
            Self::Devices => "devices",
            Self::Pair { .. } => "pair",
            Self::Set { .. } => "set",
        }
    }
}
#[derive(Clone, ValueEnum)]
enum Power {
    On,
    Off,
}
#[derive(Clone, ValueEnum)]
enum Color {
    Red,
    Green,
    Blue,
    White,
}
#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    if matches!(args.command, Commands::Skill) {
        // Offline and instant: no telemetry.
        return run(args).await;
    }
    let _telemetry = hatchhome_telemetry::init("hatchhome-cli");
    let started = Instant::now();
    let action = args.command.name();
    let span = info_span!(
        "hatchhome-cli",
        otel.kind = "client",
        command = action,
        otel.status_code = tracing::field::Empty,
        otel.status_description = tracing::field::Empty,
    );
    let result = run(args).instrument(span.clone()).await;
    if let Err(error) = &result {
        let message = format!("{error:#}");
        span.record("otel.status_code", "ERROR");
        span.record("otel.status_description", message.as_str());
        warn!(parent: &span, error = %message, "command failed");
    }
    record_run(action, result.is_ok(), started.elapsed().as_secs_f64());
    result
}

fn record_run(action: &'static str, ok: bool, seconds: f64) {
    let meter = hatchhome_telemetry::meter("hatchhome-cli");
    let attrs = [
        hatchhome_telemetry::KeyValue::new("command", action),
        hatchhome_telemetry::KeyValue::new("outcome", if ok { "ok" } else { "error" }),
    ];
    meter
        .u64_counter("hatchhome.cli.invocations")
        .with_description("hatchhome-cli runs")
        .build()
        .add(1, &attrs);
    meter
        .f64_histogram("hatchhome.cli.duration")
        .with_unit("s")
        .with_description("Wall time of a hatchhome-cli run")
        .build()
        .record(seconds, &attrs);
}

async fn run(args: Args) -> Result<()> {
    let req = match args.command {
        Commands::Skill => {
            io::stdout()
                .lock()
                .write_all(include_bytes!("../skills/hatchhome/SKILL.md"))?;
            return Ok(());
        }
        Commands::Status => Request::Status,
        Commands::Devices => Request::Devices,
        Commands::Pair { seconds } => Request::Pair { seconds },
        Commands::Set {
            target,
            power,
            brightness,
            color,
        } => Request::Set {
            target,
            on: power.map(|p| matches!(p, Power::On)),
            brightness,
            color: color.map(|c| {
                match c {
                    Color::Red => "red",
                    Color::Green => "green",
                    Color::Blue => "blue",
                    Color::White => "white",
                }
                .to_string()
            }),
        },
    };
    let exchange = info_span!(
        "controller_request",
        otel.kind = "client",
        action = req.action()
    );
    let response: Response = async {
        let stream = UnixStream::connect(&args.socket)
            .await
            .with_context(|| format!("connecting to {}", args.socket.display()))?;
        let (read, mut write) = stream.into_split();
        let mut payload = serde_json::to_vec(&Envelope {
            request: req,
            traceparent: hatchhome_telemetry::current_traceparent(),
        })?;
        payload.push(b'\n');
        write.write_all(&payload).await?;
        let mut line = String::new();
        BufReader::new(read).read_line(&mut line).await?;
        serde_json::from_str(&line).context("invalid service response")
    }
    .instrument(exchange)
    .await?;
    println!("{}", serde_json::to_string_pretty(&response.data)?);
    if !response.ok {
        bail!("controller request failed");
    }
    Ok(())
}
