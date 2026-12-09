Name:           hatchhome-service
Version:        0.1.0
Release:        3%{?dist}
Summary:        Local HatchHome Zigbee controller
License:        MIT
Source0:        hatchhome-service
Source1:        hatchhome.service
Source2:        README.md
Requires:       systemd
Recommends:     hatchhome-cli%{?_isa}
%global debug_package %{nil}

%description
HatchHome controls a local Zigbee coordinator and exposes a Unix socket to its
desktop and command-line clients. The packaged daemon runs as a systemd user service.

%install
install -Dm755 %{SOURCE0} %{buildroot}%{_bindir}/hatchhome-service
install -Dm644 %{SOURCE1} %{buildroot}%{_userunitdir}/hatchhome.service
install -Dm644 %{SOURCE2} %{buildroot}%{_docdir}/%{name}/README.md

%files
%{_bindir}/hatchhome-service
%{_userunitdir}/hatchhome.service
%doc %{_docdir}/%{name}/README.md

%changelog
* Wed Dec 09 2026 Kerry Hatcher <kerry@kerryhatcher.com> - 0.1.0-3
- Export OpenTelemetry traces, logs, and metrics when OTEL_EXPORTER_OTLP_ENDPOINT is set.

* Thu Dec 03 2026 Kerry Hatcher <kerry@kerryhatcher.com> - 0.1.0-2
- Move the command-line client to its own recommended package.

* Wed Dec 02 2026 Kerry Hatcher <kerry@kerryhatcher.com> - 0.1.0-1
- Package the controller, CLI, and systemd user unit.
