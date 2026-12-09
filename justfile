default: scan

build-flatpak:
    ./packaging/flatpak/build.sh

build-rpms: build-rpm-service build-rpm-cli build-rpm-desktop

build-rpm-service:
    ./packaging/rpm/build.sh service

build-rpm-cli:
    ./packaging/rpm/build.sh cli

build-rpm-desktop:
    ./packaging/rpm/build.sh desktop

[positional-arguments]
publish-rpms *args:
    ./packaging/rpm/publish.sh "$@"

scan:
    python3 scripts/security_scan.py all

scan-trivy:
    python3 scripts/security_scan.py trivy

scan-secrets:
    python3 scripts/security_scan.py secrets

scan-actions:
    python3 scripts/security_scan.py actions
