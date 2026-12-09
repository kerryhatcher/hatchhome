# Hatchhome

A local Zigbee controller in Rust. The Cargo workspace contains `hatchhome-core` (shared protocol), `hatchhome-service` (persistent controller), `hatchhome-cli` (command-line management), and `hatchhome-desktop` (Slint desktop app). The service uses `zigbee-host` and its ZNP adapter to talk directly to the Sonoff coordinator.

```sh
cargo build --release --workspace
systemctl --user status hatchhome.service
journalctl --user -u hatchhome.service -f

target/release/hatchhome-cli status
target/release/hatchhome-cli devices
target/release/hatchhome-cli set "Living Room" --color white --brightness 100
target/release/hatchhome-cli set "Desk Lamp" --power off
target/release/hatchhome-cli pair 120
```

The installed user service starts automatically. Rebuild and run `systemctl --user restart hatchhome.service` after modifying the service. `pair 0` closes pairing. `set` accepts `--power on|off`, `--brightness 1..100`, and `--color red|green|blue|white`. It exits nonzero if a device does not acknowledge a command.

Run `hatchhome-cli --skill` to print the agent skill as Markdown, even when the controller is offline. Both `-h` and `--help` list the command.

The private local Unix socket defaults to `/tmp/hatchhome.sock` when running the service directly. Set `HATCHHOME_SOCKET` for the service and its clients to change it. Supply the coordinator's serial path with `ZIGBEE_DEVICE` or `--device`. The service also accepts `HATCHHOME_DB`, `HATCHHOME_STORE`, and `HATCHHOME_BACKUP` to override its state paths.

## Desktop app

With the controller service running, launch the app from a Linux graphical session:

```sh
cargo run --locked -p hatchhome-desktop
```

Use **Refresh** to read coordinator status and load devices and saved groups. Select a device or group to send power, brightness, or color commands. The app shows the command result, including which group members failed to acknowledge it. The brightness and color inputs are values to send. Current device values are unavailable through the service.

Use the arrow next to a group to show or hide its devices. Select the group name to control the group, or select an indented device to control it individually. The top level lists groups and ungrouped devices.

Choose a duration and select **Open pairing**, then put the new device in pairing mode. Select **Refresh** after the device joins. Use **Close pairing** to end the window early.

The app shows controls based on the capabilities reported by the controller. A group offers only the controls shared by all its members. Older service versions can still list devices, but they need to be rebuilt and restarted to report capabilities for device controls. Use `--socket /path/to/controller.sock` or `HATCHHOME_SOCKET` to connect to a different socket.

### Flatpak

Build the desktop bundle with Flatpak, ImageMagick, and the Freedesktop SDK from Flathub:

```sh
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install --user flathub org.freedesktop.Platform//25.08 org.freedesktop.Sdk//25.08 org.freedesktop.Sdk.Extension.rust-stable//25.08
just build-flatpak
flatpak install --user "./target/flatpak/HatchHome-$(flatpak --default-arch).flatpak"
```

On a host running `hatchhome.service`, install the user socket proxy once:

```sh
units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
install -Dm644 packaging/flatpak/hatchhome-flatpak.socket "$units/hatchhome-flatpak.socket"
install -Dm644 packaging/flatpak/hatchhome-flatpak.service "$units/hatchhome-flatpak.service"
systemctl --user daemon-reload
systemctl --user enable --now hatchhome-flatpak.socket
flatpak run org.hatchhome.HatchHome
```

The Flatpak contains the desktop app. The Zigbee service runs on the host. The proxy forwards the private socket at `$XDG_RUNTIME_DIR/hatchhome/controller.sock` to `/tmp/hatchhome.sock`. If the host service uses a custom socket, set the final argument of the proxy service's `ExecStart` to that path.

The [HatchHome SVG logo](crates/hatchhome-desktop/ui/assets/hatchhome.svg) is the source for the window icon and the Flatpak launcher icons. Run `./packaging/flatpak/render-icons.sh` to regenerate the PNG exports in `packaging/flatpak/icons`.

### Fedora service RPM

The signed Fedora repository is available at `rpm.kerryhatcher.com`. The first build targets Fedora 45 on x86-64.

```sh
sudo dnf config-manager addrepo --from-repofile=https://rpm.kerryhatcher.com/kerryhatcher.repo
sudo dnf install hatchhome-service
```

Create `${XDG_CONFIG_HOME:-$HOME/.config}/hatchhome/service.env` with `ZIGBEE_DEVICE=/dev/serial/by-id/<coordinator>`. Put the existing Zigbee database and any host device store and backup in `${XDG_STATE_HOME:-$HOME/.local/state}/hatchhome/`. Use the filenames in the service defaults or set `HATCHHOME_DB`, `HATCHHOME_STORE`, and `HATCHHOME_BACKUP` in `service.env`. Keep the state directory private because it contains network credentials.

When upgrading a working source installation, stop the old service before copying its database and move its local unit out of the systemd search path so the RPM's unit takes precedence. Disable `hatchhome-flatpak.socket` if you installed the old proxy. The RPM service provides the same private socket directly.

```sh
systemctl --user daemon-reload
systemctl --user enable --now hatchhome.service
hatchhome-cli status
```

Build the service RPM on the target Fedora release with `just build-rpm-service`. The public signing key fingerprint is `2A53 371A ECF8 9AE7 77DE 052D 8F37 A562 90AB A512`.

### Fedora CLI RPM

Install the command-line client with `sudo dnf install hatchhome-cli`. If you have the original service RPM, DNF upgrades it to transfer ownership of `hatchhome-cli` to the new package. The CLI can print its agent guide offline. Device commands use the local HatchHome service.

Build the CLI RPM with `just build-rpm-cli`.

### Fedora desktop RPM

Install the native desktop app from the same repository with `sudo dnf install hatchhome-desktop`. DNF also installs the service package when needed. Start **HatchHome** from the application menu or run `hatchhome-desktop`. The native package and Flatpak share the HatchHome launcher identity.

Build the desktop RPM with `just build-rpm-desktop`, or build all three RPMs with `just build-rpms`. The desktop build requires Python 3 and `desktop-file-validate` from `desktop-file-utils`.

### Publishing Fedora RPMs

Run `just build-rpms` on the Fedora release and architecture you intend to publish. Preview the upload with `just publish-rpms --dry-run`. Add `--cli` to publish the CLI and service together without building the desktop RPM.

To publish, install `createrepo_c` and `rpm-sign`, authenticate Wrangler with R2 write access, and set `CLOUDFLARE_ACCOUNT_ID` to the bucket's account. Run `just publish-rpms` with the `kudzu-fedora` signing key available in GPG. The command downloads the existing repository using DNF's `reposync`, adds and signs unpublished builds, and publishes signed metadata to `rpm.kerryhatcher.com`. Increment a package's RPM version or release to publish an update. Run one publisher at a time when releasing from different machines.

## Telemetry

The service, CLI, and desktop app export OpenTelemetry traces, logs, and metrics over OTLP/HTTP. Export is off unless `OTEL_EXPORTER_OTLP_ENDPOINT` is set, and the programs keep writing the same readable lines to stderr either way. Point the variable at a local OpenTelemetry Collector, for example `http://127.0.0.1:4318`, and let the collector forward to OpenObserve. Do not put OpenObserve credentials in HatchHome. The standard `OTEL_EXPORTER_OTLP_*`, `OTEL_SERVICE_NAME`, `OTEL_SDK_DISABLED`, and `RUST_LOG` variables apply.

- **Service:** add `OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4318` to `~/.config/hatchhome/service.env` and run `systemctl --user restart hatchhome.service`.
- **CLI and desktop app:** set the variable in the shell, or in a file under `~/.config/environment.d/` to cover desktop launches after the next login.

A request keeps one trace across programs. The CLI or desktop app sends a W3C `traceparent` with each socket request, so a `hatchhome-cli` or `operation` span, its `controller_request` span, the service `request` span, and each `zcl_command` span share a trace ID. Older clients and services stay compatible because the field is optional.

| Metric | Program | Attributes |
| --- | --- | --- |
| `hatchhome.requests`, `hatchhome.request.duration` | service | `action`, `outcome` |
| `hatchhome.zcl.commands`, `hatchhome.zcl.command.duration` | service | `cluster`, `outcome` |
| `hatchhome.zigbee.events` | service | `event` |
| `hatchhome.devices` | service | none |
| `hatchhome.cli.invocations`, `hatchhome.cli.duration` | CLI | `command`, `outcome` |
| `hatchhome.desktop.operations`, `hatchhome.desktop.operation.duration` | desktop | `operation`, `outcome` |

When a device answers a command with something other than a success Default Response, the service logs the raw frame in a `WARN` record named `unexpected ZCL response`.

## Security scans

Install `just`, Python 3, Trivy, TruffleHog, and actionlint. Run `just scan` from the repository to run all three checks, or use `just scan-trivy`, `just scan-secrets`, and `just scan-actions` individually.

Trivy checks dependencies and configuration for high and critical findings. TruffleHog checks working files and Git history and reports finding locations without printing credential values or verifying credentials against external services. Working-file scans use Git's file list, which excludes ignored untracked files such as the Zigbee database. actionlint checks the GitHub Actions workflows.

GitHub Actions runs these checks on pull requests and pushes to `main`. Pull requests limit the Git history scan to commits after the PR base. The workflow pins actions to full commit SHAs and verifies the scanner download checksums.

## Network migration and data

On first startup, the service reads the most recent Zigpy network identity from `zigbee.db`, converts its paired devices and endpoints to `zigbee-host-devices.json`, and resumes the coordinator's existing network. It does not restore or overwrite the coordinator from that backup. A local patch to `zigbee-host` prevents forming a new network if the coordinator has none; a mismatched network also fails closed. `zigbee-host-backup.json` is a separate backup made by the native host. The original database snapshot is `zigbee-before-rust-migration.db`.

The SQLite database remains in use for saved groups and custom device names, and provides the network identity for startup. New paired devices are stored in the host JSON and can be addressed by IEEE address. Keep the database, snapshot, and host backup private: they contain Zigbee network credentials. The device store and backup are excluded from Git.

The scripts `pair-bulbs.py`, `set-bulb-colors.py`, and `scan-zigbee.sh` are legacy utilities. Set `ZIGBEE_DEVICE` and stop the service before using them. The color utility accepts one or more `IEEE=COLOR` arguments. The scan utility temporarily modifies radio configuration and resets the radio.
