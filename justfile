default: scan

scan:
    python3 scripts/security_scan.py all

scan-trivy:
    python3 scripts/security_scan.py trivy

scan-secrets:
    python3 scripts/security_scan.py secrets

scan-actions:
    python3 scripts/security_scan.py actions
