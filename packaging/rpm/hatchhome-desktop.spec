Name:           hatchhome-desktop
Version:        0.1.0
Release:        2%{?dist}
Summary:        Desktop app for the HatchHome Zigbee controller
License:        MIT AND LicenseRef-Slint-Royalty-free-2.0
Source0:        hatchhome-desktop
Source1:        org.hatchhome.HatchHome.desktop
Source2:        org.hatchhome.HatchHome.metainfo.xml
Source3:        hatchhome-icons.tar
Source4:        LicenseRef-Slint-Royalty-free-2.0.md
Requires:       hatchhome-service >= %{version}
Requires:       hicolor-icon-theme
Requires:       fontconfig%{?_isa}
Requires:       libwayland-client%{?_isa}
Requires:       libxkbcommon%{?_isa}
Requires:       libxkbcommon-x11%{?_isa}
Requires:       libX11%{?_isa}
Requires:       libX11-xcb%{?_isa}
Requires:       libXcursor%{?_isa}
Requires:       libXi%{?_isa}
Requires:       libglvnd-egl%{?_isa}
Requires:       libglvnd-glx%{?_isa}
%global debug_package %{nil}

%description
Browse Zigbee devices and groups, control switches and lights, and open
pairing through the local HatchHome service.

%install
install -Dm755 %{SOURCE0} %{buildroot}%{_bindir}/hatchhome-desktop
install -Dm644 %{SOURCE1} %{buildroot}%{_datadir}/applications/org.hatchhome.HatchHome.desktop
install -Dm644 %{SOURCE2} %{buildroot}%{_metainfodir}/org.hatchhome.HatchHome.metainfo.xml
install -d %{buildroot}%{_datadir}/icons/hicolor
tar -xf %{SOURCE3} -C %{buildroot}%{_datadir}/icons/hicolor
install -Dm644 %{SOURCE4} %{buildroot}%{_datadir}/licenses/%{name}/LicenseRef-Slint-Royalty-free-2.0.md

%files
%{_bindir}/hatchhome-desktop
%{_datadir}/applications/org.hatchhome.HatchHome.desktop
%{_metainfodir}/org.hatchhome.HatchHome.metainfo.xml
%{_datadir}/icons/hicolor/*/apps/org.hatchhome.HatchHome.*
%license %{_datadir}/licenses/%{name}/LicenseRef-Slint-Royalty-free-2.0.md

%changelog
* Wed Dec 09 2026 Kerry Hatcher <kerry@kerryhatcher.com> - 0.1.0-2
- Export OpenTelemetry traces, logs, and metrics when OTEL_EXPORTER_OTLP_ENDPOINT is set.

* Wed Dec 02 2026 Kerry Hatcher <kerry@kerryhatcher.com> - 0.1.0-1
- Package the desktop application, launcher and icons.
