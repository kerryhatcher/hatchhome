#!/usr/bin/env bash
set -euo pipefail

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
cd "$root"

usage() {
    printf 'Usage: %s [--dry-run] [--cli]\nPublish current service, CLI, and desktop RPMs. With --cli, publish only the service and CLI RPMs.\n' "$0"
}
dry_run=0
package_types=(service cli desktop)
for arg in "$@"; do
    case "$arg" in
        --dry-run) dry_run=1 ;;
        --cli) package_types=(service cli) ;;
        -h|--help) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done

fail() { printf '%s\n' "$*" >&2; exit 1; }

base=https://rpm.kerryhatcher.com
bucket=rpm-kerryhatcher-com
signer=2A53371AECF89AE777DE052D8F37A56290ABA512
fedora=$(rpm --eval '%{?fedora}')
architecture=$(rpm --eval '%{_arch}')
[[ "$fedora" =~ ^[0-9]+$ && "$architecture" =~ ^[a-zA-Z0-9_]+$ ]] || fail 'Build and publish on the target Fedora release.'
prefix="fedora/$fedora/$architecture"
index_url="$base/$prefix/repodata/repomd.xml"
packages=()
rpm_filename='%{NAME}-%{VERSION}-%{RELEASE}.%{ARCH}.rpm\n'
for package_type in "${package_types[@]}"; do
    filename=$(rpmspec -q --qf "$rpm_filename" "packaging/rpm/hatchhome-$package_type.spec")
    artifact="target/rpm-build/RPMS/$architecture/$filename"
    [[ -f "$artifact" ]] || fail "Missing $artifact. Run just build-rpm-$package_type first."
    [[ "$(rpm -qp --qf "$rpm_filename" "$artifact")" == "$filename" ]] ||
        fail "Package header does not match its expected name: $artifact"
    packages+=("$artifact")
done

mkdir -p target/rpm-repo
exec 9>target/rpm-repo/publish.lock
flock -n 9 || fail 'An RPM publish is already running in this checkout.'
work=$(mktemp -d "$root/target/rpm-repo/publish.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
repo="$work/repo"
install -d "$repo/Packages" "$work/root/etc/yum.repos.d" "$work/rpmdb"
install -dm700 "$work/gpg"

download() { curl -fsSL --proto '=https' --retry 2 --max-time 120 "$1" -o "$2"; }
read_index() { curl -sSL --proto '=https' --retry 2 --max-time 30 -o "$1" -w '%{http_code}' "$index_url"; }
download "$base/RPM-GPG-KEY-kudzu-fedora" "$work/public-key"
fingerprint=$(gpg --batch --homedir "$work/gpg" --show-keys --with-colons "$work/public-key" |
    awk -F: '$1 == "fpr" && !seen++ {print $10}')
[[ "$fingerprint" == "$signer" ]] || fail 'The published signing key has an unexpected fingerprint.'
gpg --batch --homedir "$work/gpg" --import "$work/public-key"
rpmkeys --dbpath "$work/rpmdb" --import "$work/public-key"

baseline=$(read_index "$work/baseline.xml")
case "$baseline" in
    200)
        download "$index_url.asc" "$work/baseline.xml.asc"
        gpg --homedir "$work/gpg" --batch --verify "$work/baseline.xml.asc" "$work/baseline.xml"
        cp packaging/rpm/kerryhatcher.repo "$work/root/etc/yum.repos.d/"
        dnf5 --installroot="$work/root" --releasever="$fedora" --assumeyes --repo=kerryhatcher \
            --setopt=kerryhatcher.skip_if_unavailable=0 reposync --download-metadata \
            --norepopath --destdir="$repo"
        cmp -s "$work/baseline.xml" "$repo/repodata/repomd.xml" ||
            fail 'Repository metadata changed during the mirror. Retry the publish.'
        ;;
    404) ;;
    *) fail "Could not read the repository index (HTTP $baseline)." ;;
esac

updates=()
for artifact in "${packages[@]}"; do
    filename=${artifact##*/}
    if [[ -n "$(find "$repo" -type f -name "$filename" -print -quit)" ]]; then
        printf 'Already published: %s\n' "$filename"
    else
        updates+=("$artifact")
        printf 'New package: %s\n' "$filename"
    fi
done
if ((${#updates[@]} == 0)); then
    printf '%s\n' 'Nothing to publish. Bump the RPM release or version to publish a changed build.'
    exit 0
fi
if ((dry_run)); then
    printf 'Dry run complete. Release destination: %s/%s/\n' "$base" "$prefix"
    exit 0
fi

for tool in rpmsign createrepo_c wrangler; do
    command -v "$tool" >/dev/null || fail "Install $tool before publishing."
done
[[ -n "${CLOUDFLARE_ACCOUNT_ID:-}" ]] || fail 'Set CLOUDFLARE_ACCOUNT_ID for the R2 bucket.'

for artifact in "${updates[@]}"; do
    signed="$repo/Packages/${artifact##*/}"
    cp "$artifact" "$signed"
    rpmsign --resign --key-id "$signer" "$signed"
    rpmkeys --dbpath "$work/rpmdb" --checksig "$signed"
done
createrepo_c --update --unique-md-filenames "$repo"
gpg --batch --yes --armor --detach-sign --local-user "$signer" "$repo/repodata/repomd.xml"
gpg --homedir "$work/gpg" --batch --verify "$repo/repodata/repomd.xml.asc" "$repo/repodata/repomd.xml"

upload() {
    local key=$1 file=$2
    shift 2
    wrangler r2 object put "$bucket/$prefix/$key" --remote --file "$file" "$@"
}

check_baseline() {
    local current
    current=$(read_index "$work/current.xml") || return 1
    [[ "$current" == "$baseline" ]] &&
        { [[ "$baseline" == 404 ]] || cmp -s "$work/baseline.xml" "$work/current.xml"; }
}

check_baseline || fail 'The remote repository changed. Retry the publish.'
for artifact in "${updates[@]}"; do
    filename=${artifact##*/}
    upload "Packages/$filename" "$repo/Packages/$filename" --cache-control 'public, max-age=31536000, immutable'
done
for metadata in "$repo"/repodata/*; do
    filename=${metadata##*/}
    case "$filename" in repomd.xml|repomd.xml.asc) continue ;; esac
    upload "repodata/$filename" "$metadata" --cache-control 'public, max-age=31536000, immutable'
done
check_baseline || fail 'The remote repository changed before index activation. Retry the publish.'

if ! upload repodata/repomd.xml.asc "$repo/repodata/repomd.xml.asc" --content-type application/pgp-signature --cache-control no-cache ||
    ! upload repodata/repomd.xml "$repo/repodata/repomd.xml" --content-type application/xml --cache-control no-cache; then
    if [[ "$baseline" == 200 ]] && check_baseline; then
        upload repodata/repomd.xml.asc "$work/baseline.xml.asc" --content-type application/pgp-signature --cache-control no-cache ||
            fail 'Index upload and signature restoration both failed. Check the public repository.'
    fi
    fail 'Index upload failed. Check the public repository before retrying.'
fi

download "$index_url" "$work/published.xml"
download "$index_url.asc" "$work/published.xml.asc"
cmp "$repo/repodata/repomd.xml" "$work/published.xml"
gpg --homedir "$work/gpg" --batch --verify "$work/published.xml.asc" "$work/published.xml"
printf 'Published and verified %s/%s/\n' "$base" "$prefix"
