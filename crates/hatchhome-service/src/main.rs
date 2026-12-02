mod migration;
use anyhow::{Context, Result, bail};
use clap::Parser;
use hatchhome_core::{Request, Response};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{
    os::unix::fs::{FileTypeExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    time::timeout,
};
use zigbee_host::{
    Host, HostConfig, RawZcl, StartMode, ZnpAdapter,
    port::{self, FlowControl},
};
use zigbee_primitives::Ieee;

const ON_OFF_CLUSTER: u16 = 0x0006;
const LEVEL_CONTROL_CLUSTER: u16 = 0x0008;
const COLOR_CONTROL_CLUSTER: u16 = 0x0300;

#[derive(Parser)]
#[command(about = "Persistent local Zigbee coordinator service")]
struct Args {
    #[arg(long, env = "HATCHHOME_SOCKET", default_value = "/tmp/hatchhome.sock")]
    socket: PathBuf,
    #[arg(long, env = "HATCHHOME_DB", default_value = "zigbee.db")]
    database: PathBuf,
    #[arg(
        long,
        env = "HATCHHOME_STORE",
        default_value = "zigbee-host-devices.json"
    )]
    store: PathBuf,
    #[arg(
        long,
        env = "HATCHHOME_BACKUP",
        default_value = "zigbee-host-backup.json"
    )]
    backup: PathBuf,
    #[arg(long, env = "ZIGBEE_DEVICE")]
    device: String,
}

fn targets(db: &Connection, host: &Host<ZnpAdapter>, target: &str) -> Result<Vec<Ieee>> {
    let mut s = db.prepare("SELECT ieee FROM user_device_group_members WHERE group_name=?1 COLLATE NOCASE UNION SELECT ieee FROM user_device_names WHERE name=?1 COLLATE NOCASE UNION SELECT ieee FROM zigbee_devices_v17 WHERE ieee=?1 COLLATE NOCASE")?;
    let rows = s
        .query_map([target], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.is_empty() {
        if let Ok(ieee) = target.parse::<Ieee>()
            && host.device(ieee).is_some()
        {
            return Ok(vec![ieee]);
        }
        let matching: Vec<_> = host
            .devices()
            .into_iter()
            .filter(|d| {
                d.name
                    .as_deref()
                    .is_some_and(|name| name.eq_ignore_ascii_case(target))
            })
            .map(|d| d.ieee)
            .collect();
        if !matching.is_empty() {
            return Ok(matching);
        }
        bail!("Unknown device or group: {target}");
    }
    rows.iter()
        .map(|s| {
            s.parse()
                .map_err(|e| anyhow::anyhow!("invalid device address: {e}"))
        })
        .collect()
}

async fn command(
    host: &Host<ZnpAdapter>,
    ieee: Ieee,
    cluster: u16,
    command: u8,
    data: &[u8],
) -> Result<()> {
    let device = host
        .device(ieee)
        .context("device not found in Zigbee host store")?;
    let ep = device
        .endpoint_with(cluster)
        .with_context(|| format!("device lacks cluster {cluster:04x}"))?;
    let mut frame = vec![0x01, 0, command];
    frame.extend_from_slice(data);
    let response = host
        .zcl_raw(
            ieee,
            RawZcl {
                endpoint: ep.endpoint,
                cluster,
                frame,
                profile: Some(0x0104),
                source_endpoint: 1,
                response: true,
                timeout: Some(Duration::from_secs(12)),
            },
        )
        .await?
        .context("missing device response")?;
    // ZCL default response: frame control, transaction sequence, command 0x0b,
    // original command, status. Require success rather than just delivery.
    if response.len() < 5 || response[2] != 0x0b || response[3] != command || response[4] != 0 {
        bail!("device rejected or returned unexpected ZCL response");
    }
    Ok(())
}

async fn handle(host: &Host<ZnpAdapter>, db_path: &Path, req: Request) -> Result<Value> {
    match req {
        Request::Status => {
            let n = host.network();
            Ok(json!({"channel": n.channel, "coordinator": n.ieee.to_string(), "connected": true}))
        }
        Request::Devices => {
            let db = migration::open_db(db_path)?;
            let mut stmt = db.prepare(
                "SELECT group_name, ieee FROM user_device_group_members ORDER BY group_name, ieee",
            )?;
            let groups: Vec<Value> = stmt
                .query_map([], |r| {
                    Ok(json!({"name":r.get::<_,String>(0)?,"ieee":r.get::<_,String>(1)?}))
                })?
                .collect::<rusqlite::Result<_>>()?;
            let devices: Vec<Value> = host
                .devices()
                .iter()
                .map(|device| {
                    json!({
                        "ieee": device.ieee.to_string(),
                        "name": device.name,
                        "manufacturer": device.manufacturer,
                        "model": device.model,
                        "capabilities": {
                            "power": device.endpoint_with(ON_OFF_CLUSTER).is_some(),
                            "brightness": device.endpoint_with(LEVEL_CONTROL_CLUSTER).is_some(),
                            "color": device.endpoint_with(COLOR_CONTROL_CLUSTER).is_some(),
                        },
                    })
                })
                .collect();
            Ok(json!({"devices":devices,"groups":groups}))
        }
        Request::Pair { seconds } => {
            if seconds > 254 {
                bail!("Pairing duration must be 0–254 seconds");
            }
            host.permit_join(seconds, None).await?;
            Ok(json!({"pairing_seconds":seconds}))
        }
        Request::Set {
            target,
            on,
            brightness,
            color,
        } => {
            if on.is_none() && brightness.is_none() && color.is_none() {
                bail!("Specify on/off, brightness, or color");
            }
            if brightness.is_some_and(|v| !(1..=100).contains(&v)) {
                bail!("Brightness must be 1–100");
            }
            let selected_color = match color.as_deref() {
                None => None,
                Some("white") => Some((10, vec![250, 0, 5, 0])),
                Some("red") => Some((7, vec![0x73, 0xb3, 0x8b, 0x4c, 5, 0])),
                Some("green") => Some((7, vec![0x07, 0x2c, 0x3f, 0xbf, 5, 0])),
                Some("blue") => Some((7, vec![0xd0, 0x22, 0x3d, 0x0a, 5, 0])),
                Some(_) => bail!("Color must be red, green, blue, or white"),
            };
            let addresses = targets(&migration::open_db(db_path)?, host, &target)?;
            let mut results = Vec::new();
            for ieee in addresses {
                let result: Result<()> = async {
                    if let Some((cmd, data)) = &selected_color {
                        command(host, ieee, COLOR_CONTROL_CLUSTER, *cmd, data).await?;
                    }
                    if let Some(brightness) = brightness {
                        let level = ((u16::from(brightness) * 254 + 50) / 100).max(1) as u8;
                        command(host, ieee, LEVEL_CONTROL_CLUSTER, 4, &[level, 5, 0]).await?;
                    }
                    if let Some(on) = on {
                        command(host, ieee, ON_OFF_CLUSTER, u8::from(on), &[]).await?;
                    }
                    Ok(())
                }
                .await;
                results.push(match result {
                    Ok(()) => json!({"ieee":ieee.to_string(),"ok":true}),
                    Err(e) => json!({"ieee":ieee.to_string(),"ok":false,"error":e.to_string()}),
                });
            }
            Ok(json!({"results":results}))
        }
    }
}

async fn serve(stream: UnixStream, host: &Host<ZnpAdapter>, db: &Path) -> Result<()> {
    let (read, mut write) = stream.into_split();
    let mut input = BufReader::new(read).take(65537);
    let mut line = String::new();
    timeout(Duration::from_secs(10), input.read_line(&mut line)).await??;
    let response = if line.len() > 65536 {
        Response::error("Request too large")
    } else {
        match serde_json::from_str::<Request>(&line) {
            Ok(req) => match handle(host, db, req).await {
                Ok(data) => {
                    let ok = data
                        .get("results")
                        .and_then(Value::as_array)
                        .is_none_or(|r| r.iter().all(|v| v["ok"] == true));
                    Response { ok, data }
                }
                Err(e) => Response::error(e),
            },
            Err(e) => Response::error(format!("Invalid request: {e}")),
        }
    };
    let mut data = serde_json::to_vec(&response)?;
    data.push(b'\n');
    write.write_all(&data).await?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let db = migration::open_db(&args.database)?;
    let settings = migration::network_settings(&db)?;
    let count = migration::migrate_devices(&db, &args.store)?;
    drop(db);
    eprintln!("Loaded {count} devices from migrated store");
    if let Ok(meta) = std::fs::symlink_metadata(&args.socket) {
        if !meta.file_type().is_socket() {
            bail!("Socket path exists and is not a socket");
        }
        if UnixStream::connect(&args.socket).await.is_ok() {
            bail!("Service already running at {}", args.socket.display());
        }
        std::fs::remove_file(&args.socket)?;
    }
    let io = port::open(&args.device, 115200, FlowControl::None)
        .await
        .context("opening coordinator")?;
    let (adapter, events) =
        ZnpAdapter::connect(io, zigbee_znp::client::ClientConfig::default()).await?;
    let config = HostConfig {
        store_path: Some(args.store),
        backup_path: Some(args.backup),
        ..HostConfig::default()
    };
    let (host, mut events) = Host::start(
        adapter,
        events,
        StartMode::Normal {
            settings,
            replace_other: false,
        },
        config,
    )
    .await
    .context("resuming existing network")?;
    let listener = UnixListener::bind(&args.socket)?;
    std::fs::set_permissions(&args.socket, std::fs::Permissions::from_mode(0o600))?;
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    eprintln!("Controller listening on {}", args.socket.display());
    let mut failed = false;
    loop {
        tokio::select! {
            result = listener.accept() => { let (stream, _) = result?; if let Err(e) = serve(stream, &host, &args.database).await { eprintln!("Client error: {e:#}"); } }
            event = events.recv() => match event { Some(zigbee_host::HostEvent::AdapterFailed { reason }) => { eprintln!("Zigbee adapter failed: {reason}"); failed = true; break; }, Some(event) => eprintln!("{event:?}"), None => { eprintln!("Zigbee host stopped"); failed = true; break; } },
            _ = tokio::signal::ctrl_c() => break,
            _ = terminate.recv() => break,
        }
    }
    let result = host.shutdown().await;
    std::fs::remove_file(&args.socket)?;
    result?;
    if failed {
        bail!("Zigbee adapter stopped");
    }
    Ok(())
}
