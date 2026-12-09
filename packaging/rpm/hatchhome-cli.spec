Name:           hatchhome-cli
Version:        0.1.0
Release:        2%{?dist}
Summary:        Command-line client for the HatchHome Zigbee controller
License:        MIT
Source0:        hatchhome-cli
Source1:        LICENSE
Conflicts:      hatchhome-service < 0.1.0-2
%global debug_package %{nil}

%description
List and control Zigbee devices and manage pairing through the HatchHome
service. Use hatchhome-cli --skill to print the AI agent guide offline.

%install
install -Dm755 %{SOURCE0} %{buildroot}%{_bindir}/hatchhome-cli
install -Dm644 %{SOURCE1} %{buildroot}%{_licensedir}/%{name}/LICENSE

%files
%{_bindir}/hatchhome-cli
%license %{_licensedir}/%{name}/LICENSE

%changelog
* Wed Dec 09 2026 Kerry Hatcher <kerry@kerryhatcher.com> - 0.1.0-2
- Export OpenTelemetry traces and metrics when OTEL_EXPORTER_OTLP_ENDPOINT is set.

* Thu Dec 03 2026 Kerry Hatcher <kerry@kerryhatcher.com> - 0.1.0-1
- Package the command-line client and its embedded AI agent guide.
