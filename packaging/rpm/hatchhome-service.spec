Name:           hatchhome-service
Version:        0.1.0
Release:        1%{?dist}
Summary:        Local HatchHome Zigbee controller and command-line client
License:        MIT
Source0:        hatchhome-service
Source1:        hatchhome-cli
Source2:        hatchhome.service
Source3:        README.md
Requires:       systemd
%global debug_package %{nil}

%description
HatchHome controls a local Zigbee coordinator and exposes a Unix socket to its
desktop and command-line clients. The packaged daemon runs as a systemd user service.

%install
install -Dm755 %{SOURCE0} %{buildroot}%{_bindir}/hatchhome-service
install -Dm755 %{SOURCE1} %{buildroot}%{_bindir}/hatchhome-cli
install -Dm644 %{SOURCE2} %{buildroot}%{_userunitdir}/hatchhome.service
install -Dm644 %{SOURCE3} %{buildroot}%{_docdir}/%{name}/README.md

%files
%{_bindir}/hatchhome-service
%{_bindir}/hatchhome-cli
%{_userunitdir}/hatchhome.service
%doc %{_docdir}/%{name}/README.md

%changelog
* Wed Dec 02 2026 Kerry Hatcher <kerry@kerryhatcher.com> - 0.1.0-1
- Package the controller, CLI, and systemd user unit.
