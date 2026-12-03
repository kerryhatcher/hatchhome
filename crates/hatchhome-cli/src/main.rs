use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use hatchhome_core::{Request, Response};
use std::{io, io::Write, path::PathBuf};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
};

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
    let stream = UnixStream::connect(&args.socket)
        .await
        .with_context(|| format!("connecting to {}", args.socket.display()))?;
    let (read, mut write) = stream.into_split();
    let mut payload = serde_json::to_vec(&req)?;
    payload.push(b'\n');
    write.write_all(&payload).await?;
    let mut line = String::new();
    BufReader::new(read).read_line(&mut line).await?;
    let response: Response = serde_json::from_str(&line).context("invalid service response")?;
    println!("{}", serde_json::to_string_pretty(&response.data)?);
    if !response.ok {
        bail!("controller request failed");
    }
    Ok(())
}
