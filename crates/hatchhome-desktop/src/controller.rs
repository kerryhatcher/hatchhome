use anyhow::{Context, Result, bail, ensure};
use hatchhome_core::{Envelope, Request, Response};
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
    time::timeout,
};
use tracing::{Instrument as _, info, info_span, warn};

#[derive(Clone, Copy, Default, Deserialize)]
pub struct Capabilities {
    pub power: bool,
    pub brightness: bool,
    pub color: bool,
}

impl Capabilities {
    const ALL: Self = Self {
        power: true,
        brightness: true,
        color: true,
    };

    fn shared_with(self, other: Self) -> Self {
        Self {
            power: self.power && other.power,
            brightness: self.brightness && other.brightness,
            color: self.color && other.color,
        }
    }
}

#[derive(Deserialize)]
struct Device {
    ieee: String,
    name: Option<String>,
    manufacturer: Option<String>,
    model: Option<String>,
    capabilities: Option<Capabilities>,
}

#[derive(Deserialize)]
struct GroupMember {
    name: String,
    ieee: String,
}

#[derive(Deserialize)]
struct Inventory {
    devices: Vec<Device>,
    groups: Vec<GroupMember>,
}

#[derive(Deserialize)]
pub struct Status {
    pub connected: bool,
    pub coordinator: String,
    pub channel: u8,
}

#[derive(Clone, PartialEq, Eq)]
pub enum TargetId {
    Device(String),
    Group(String),
}

impl TargetId {
    fn address(&self) -> &str {
        match self {
            Self::Device(address) | Self::Group(address) => address,
        }
    }
}

pub struct Target {
    pub id: TargetId,
    pub name: String,
    pub details: String,
    pub capabilities: Option<Capabilities>,
    group_members: Vec<String>,
}

impl Target {
    pub fn control(&self, control: Control) -> Option<Operation> {
        let capabilities = self.capabilities?;
        let (supported, on, brightness, color, description) = match control {
            Control::Power(on) => (
                capabilities.power,
                Some(on),
                None,
                None,
                if on { "Power on" } else { "Power off" },
            ),
            Control::Brightness(level) if (1..=100).contains(&level) => (
                capabilities.brightness,
                None,
                Some(level),
                None,
                "Brightness",
            ),
            Control::Color(color) if ["white", "red", "green", "blue"].contains(&color) => {
                (capabilities.color, None, None, Some(color), "Color")
            }
            _ => return None,
        };
        supported.then(|| Operation::Command {
            request: Request::Set {
                target: self.id.address().to_owned(),
                on,
                brightness,
                color: color.map(str::to_owned),
            },
            description: format!("{description} · {}", self.name),
            // The service can wait up to 12 seconds for each member to acknowledge.
            timeout_secs: 10 + 15 * self.group_members.len().max(1) as u64,
        })
    }
}

pub enum Control {
    Power(bool),
    Brightness(u8),
    Color(&'static str),
}

impl Inventory {
    fn targets(self) -> Vec<Target> {
        let known: BTreeMap<_, _> = self
            .devices
            .iter()
            .map(|device| (address_key(&device.ieee), device.capabilities))
            .collect();
        let mut groups = BTreeMap::<String, Vec<String>>::new();
        for member in self.groups {
            groups
                .entry(member.name)
                .or_default()
                .push(address_key(&member.ieee));
        }
        let mut targets: Vec<_> = groups
            .into_iter()
            .map(|(name, mut members)| {
                members.sort_unstable();
                members.dedup();
                let capabilities = members
                    .iter()
                    .try_fold(Capabilities::ALL, |shared, member| {
                        let capability = known.get(member).copied().flatten()?;
                        Some(shared.shared_with(capability))
                    });
                Target {
                    id: TargetId::Group(name.clone()),
                    name,
                    details: if members.len() == 1 {
                        "Group · 1 member".into()
                    } else {
                        format!("Group · {} members", members.len())
                    },
                    capabilities,
                    group_members: members,
                }
            })
            .collect();
        let mut devices: Vec<_> = self
            .devices
            .into_iter()
            .map(|device| {
                let manufacturer = device
                    .manufacturer
                    .as_deref()
                    .filter(|name| !name.trim().is_empty());
                let model = device
                    .model
                    .as_deref()
                    .filter(|name| !name.trim().is_empty());
                let hardware = [manufacturer, model]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" ");
                let ieee = device.ieee;
                let name = device
                    .name
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| {
                        let suffix: String = ieee
                            .chars()
                            .skip(ieee.chars().count().saturating_sub(4))
                            .collect();
                        let label = model.or(manufacturer).unwrap_or("Device");
                        format!("{suffix} · {label}")
                    });
                let details = if hardware.is_empty() {
                    ieee.clone()
                } else {
                    format!("{hardware} · {ieee}")
                };
                Target {
                    id: TargetId::Device(ieee),
                    name,
                    details,
                    capabilities: device.capabilities,
                    group_members: Vec::new(),
                }
            })
            .collect();
        devices.sort_by_cached_key(|target| target.name.to_lowercase());
        targets.extend(devices);
        targets
    }
}

pub struct SidebarEntry {
    pub target: usize,
    pub children: Vec<usize>,
}

pub fn sidebar_entries(targets: &[Target]) -> Vec<SidebarEntry> {
    let devices: BTreeMap<_, _> = targets
        .iter()
        .enumerate()
        .filter_map(|(index, target)| match &target.id {
            TargetId::Device(address) => Some((address_key(address), index)),
            TargetId::Group(_) => None,
        })
        .collect();
    let grouped_devices: BTreeSet<_> = targets
        .iter()
        .flat_map(|target| target.group_members.iter().map(String::as_str))
        .collect();

    targets
        .iter()
        .enumerate()
        .filter_map(|(index, target)| match &target.id {
            TargetId::Group(_) => {
                let mut children: Vec<_> = target
                    .group_members
                    .iter()
                    .filter_map(|address| devices.get(address).copied())
                    .collect();
                children.sort_unstable();
                Some(SidebarEntry {
                    target: index,
                    children,
                })
            }
            TargetId::Device(address) => (!grouped_devices.contains(address_key(address).as_str()))
                .then_some(SidebarEntry {
                    target: index,
                    children: Vec::new(),
                }),
        })
        .collect()
}

fn address_key(address: &str) -> String {
    let address = address.trim().to_ascii_lowercase();
    address
        .strip_prefix("0x")
        .unwrap_or(&address)
        .replace([':', '-'], "")
}

pub enum Operation {
    Refresh,
    Command {
        request: Request,
        description: String,
        timeout_secs: u64,
    },
}

impl Operation {
    pub fn pair(seconds: u8) -> Self {
        Self::Command {
            request: Request::Pair { seconds },
            description: if seconds == 0 {
                "Close pairing".into()
            } else {
                format!("Open pairing for {seconds} seconds")
            },
            timeout_secs: 15,
        }
    }
}

pub enum Outcome {
    Refreshed(Status, Result<Vec<Target>>),
    Disconnected(anyhow::Error),
    Command(Result<String>),
}

pub struct Controller {
    pub socket: PathBuf,
}

impl Controller {
    async fn request<T: DeserializeOwned>(&self, request: Request, seconds: u64) -> Result<T> {
        let response = timeout(Duration::from_secs(seconds), self.exchange(request))
            .await
            .context("Timed out waiting for the controller")??;
        if !response.ok {
            if let Some(error) = response.data["error"].as_str() {
                bail!("{error}");
            }
            let results: CommandResults = serde_json::from_value(response.data)
                .context("Invalid controller error response")?;
            let successes = results.results.iter().filter(|result| result.ok).count();
            let failures = results
                .results
                .iter()
                .filter(|result| !result.ok)
                .map(|result| {
                    format!(
                        "{} · {}",
                        result.ieee,
                        result.error.as_deref().unwrap_or("Command failed")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            bail!(
                "{successes} of {} devices acknowledged\n{failures}",
                results.results.len()
            );
        }
        serde_json::from_value(response.data).context("Invalid controller response data")
    }

    async fn exchange(&self, request: Request) -> Result<Response> {
        let span = info_span!(
            "controller_request",
            otel.kind = "client",
            action = request.action()
        );
        self.exchange_inner(request).instrument(span).await
    }

    async fn exchange_inner(&self, request: Request) -> Result<Response> {
        let stream = UnixStream::connect(&self.socket)
            .await
            .with_context(|| format!("Connecting to {}", self.socket.display()))?;
        let (read, mut write) = stream.into_split();
        let mut payload = serde_json::to_vec(&Envelope {
            request,
            traceparent: hatchhome_telemetry::current_traceparent(),
        })?;
        payload.push(b'\n');
        write.write_all(&payload).await?;

        const MAX_RESPONSE_BYTES: u64 = 4 * 1024 * 1024;
        let mut line = String::new();
        BufReader::new(read)
            .take(MAX_RESPONSE_BYTES + 1)
            .read_line(&mut line)
            .await?;
        ensure!(
            line.ends_with('\n') && line.len() as u64 <= MAX_RESPONSE_BYTES,
            "Incomplete or oversized controller response"
        );
        serde_json::from_str(&line).context("Invalid controller response")
    }

    pub async fn execute(&self, operation: Operation) -> Outcome {
        let name = match &operation {
            Operation::Refresh => "refresh",
            Operation::Command { request, .. } => request.action(),
        };
        let span = info_span!(
            "operation",
            operation = name,
            otel.status_code = tracing::field::Empty,
            otel.status_description = tracing::field::Empty,
        );
        let started = Instant::now();
        let outcome = self.run(operation).instrument(span.clone()).await;
        let failure = match &outcome {
            Outcome::Refreshed(_, Err(error)) => Some(error),
            Outcome::Disconnected(error) | Outcome::Command(Err(error)) => Some(error),
            Outcome::Refreshed(_, Ok(_)) | Outcome::Command(Ok(_)) => None,
        };
        if let Some(error) = failure {
            let message = format!("{error:#}");
            span.record("otel.status_code", "ERROR");
            span.record("otel.status_description", message.as_str());
            warn!(parent: &span, operation = name, error = %message, "operation failed");
        } else {
            info!(parent: &span, operation = name, "operation succeeded");
        }
        record_operation(name, failure.is_none(), started.elapsed().as_secs_f64());
        outcome
    }

    async fn run(&self, operation: Operation) -> Outcome {
        match operation {
            Operation::Refresh => match self.request(Request::Status, 8).await {
                Ok(status) => {
                    let targets = self
                        .request::<Inventory>(Request::Devices, 8)
                        .await
                        .map(Inventory::targets);
                    Outcome::Refreshed(status, targets)
                }
                Err(error) => Outcome::Disconnected(error),
            },
            Operation::Command {
                request,
                description,
                timeout_secs,
            } => {
                let result = self
                    .request::<serde_json::Value>(request, timeout_secs)
                    .await
                    .map(|_| format!("Acknowledged · {description}"))
                    .with_context(|| description);
                Outcome::Command(result)
            }
        }
    }
}

fn record_operation(name: &'static str, ok: bool, seconds: f64) {
    let meter = hatchhome_telemetry::meter("hatchhome-desktop");
    let attrs = [
        hatchhome_telemetry::KeyValue::new("operation", name),
        hatchhome_telemetry::KeyValue::new("outcome", if ok { "ok" } else { "error" }),
    ];
    meter
        .u64_counter("hatchhome.desktop.operations")
        .with_description("Operations run from the desktop window")
        .build()
        .add(1, &attrs);
    meter
        .f64_histogram("hatchhome.desktop.operation.duration")
        .with_unit("s")
        .with_description("Time to finish a desktop operation")
        .build()
        .record(seconds, &attrs);
}

#[derive(Deserialize)]
struct CommandResults {
    results: Vec<DeviceResult>,
}

#[derive(Deserialize)]
struct DeviceResult {
    ieee: String,
    ok: bool,
    error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::{Control, Inventory, Operation, Request, TargetId, sidebar_entries};
    use serde_json::json;

    #[test]
    fn mixed_group_offers_controls_shared_by_its_members() {
        let inventory: Inventory = serde_json::from_value(json!({
            "devices": [
                {
                    "ieee": "00112233445566a1",
                    "capabilities": {"power": true, "brightness": false, "color": false}
                },
                {
                    "ieee": "00112233445566b2",
                    "capabilities": {"power": true, "brightness": true, "color": true}
                }
            ],
            "groups": [
                {"name": "Office", "ieee": "00:11:22:33:44:55:66:A1"},
                {"name": "Office", "ieee": "00:11:22:33:44:55:66:b2"}
            ]
        }))
        .unwrap();
        let targets = inventory.targets();
        let group = targets
            .iter()
            .find(|target| target.id == TargetId::Group("Office".into()))
            .unwrap();
        assert!(matches!(
            group.control(Control::Power(false)),
            Some(Operation::Command {
                request: Request::Set { target, on: Some(false), .. },
                ..
            }) if target == "Office"
        ));
        assert!(group.control(Control::Brightness(50)).is_none());
        assert!(group.control(Control::Color("white")).is_none());

        let relay = targets
            .iter()
            .find(|target| target.id == TargetId::Device("00112233445566a1".into()))
            .unwrap();
        assert!(relay.control(Control::Power(true)).is_some());
        assert!(relay.control(Control::Brightness(50)).is_none());
        assert!(relay.control(Control::Color("white")).is_none());
    }

    #[test]
    fn missing_capabilities_hide_controls_for_devices_and_groups() {
        let inventory: Inventory = serde_json::from_value(json!({
            "devices": [
                {"ieee": "00112233445566a1"},
                {
                    "ieee": "00112233445566b2",
                    "capabilities": {"power": true, "brightness": true, "color": true}
                }
            ],
            "groups": [
                {"name": "Legacy member", "ieee": "00112233445566a1"},
                {"name": "Legacy member", "ieee": "00112233445566b2"},
                {"name": "Missing member", "ieee": "00112233445566b2"},
                {"name": "Missing member", "ieee": "00112233445566c3"}
            ]
        }))
        .unwrap();
        let targets = inventory.targets();
        for target in &targets {
            if target.id == TargetId::Device("00112233445566b2".into()) {
                assert!(target.control(Control::Color("white")).is_some());
            } else {
                assert!(target.capabilities.is_none());
                assert!(target.control(Control::Power(true)).is_none());
            }
        }
    }

    #[test]
    fn sidebar_lists_shared_members_under_each_group_and_free_devices_at_root() {
        let inventory: Inventory = serde_json::from_value(json!({
            "devices": [
                {"ieee": "00112233445566a1", "name": "Relay"},
                {"ieee": "00112233445566b2", "name": "Shared bulb"},
                {"ieee": "00112233445566c3", "name": "Office bulb"}
            ],
            "groups": [
                {"name": "Evening", "ieee": "0x00112233445566B2"},
                {"name": "Office", "ieee": "00:11:22:33:44:55:66:b2"},
                {"name": "Office", "ieee": "00112233445566b2"},
                {"name": "Office", "ieee": "00:11:22:33:44:55:66:c3"}
            ]
        }))
        .unwrap();
        let targets = inventory.targets();
        let rows = sidebar_entries(&targets);
        let names: Vec<_> = rows
            .iter()
            .map(|row| {
                (
                    targets[row.target].name.as_str(),
                    row.children
                        .iter()
                        .map(|&index| targets[index].name.as_str())
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(
            names,
            [
                ("Evening", vec!["Shared bulb"]),
                ("Office", vec!["Office bulb", "Shared bulb"]),
                ("Relay", vec![]),
            ]
        );
    }
}
