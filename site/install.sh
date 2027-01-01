#!/bin/sh
# Installs the `inflexible` command line tool from a GitHub release.
#
#   curl -fsSL https://inflexible.dev/install.sh | sh
#
# It detects the system and the architecture, downloads the matching archive of the latest
# release, checks its SHA-256 against the release's SHA256SUMS and copies the binary into a
# directory in your home. It never uses sudo and changes nothing else.
#
# Environment variables:
#   INFLEXIBLE_VERSION       version to install, for example 0.1.0 (default: the latest release)
#   INFLEXIBLE_INSTALL_DIR   where to put the binary (default: $HOME/.local/bin)
#   INFLEXIBLE_RELEASES_URL  where releases are downloaded from (default: the GitHub repository's
#                            releases page; only change it to use a mirror or to test)
#
# Supported: macOS (Apple Silicon, Intel) and Linux with glibc (x64, arm64). On Windows, download
# the .zip from https://github.com/gustavodomenico/inflexible/releases.
set -eu

RELEASES_URL=${INFLEXIBLE_RELEASES_URL:-https://github.com/gustavodomenico/inflexible/releases}
RELEASES_URL=${RELEASES_URL%/}

say() {
    printf 'inflexible-install: %s\n' "$*"
}

fail() {
    printf 'inflexible-install: error: %s\n' "$*" >&2
    exit 1
}

have() {
    command -v "$1" >/dev/null 2>&1
}

# download URL FILE: saves the URL to FILE, failing on HTTP errors.
download() {
    if have curl; then
        curl -fsSL -o "$2" "$1" || fail "could not download $1"
    elif have wget; then
        wget -q -O "$2" "$1" || fail "could not download $1"
    else
        fail "curl or wget is required to download files"
    fi
}

# final_url URL: prints the address URL redirects to (the page of the latest release).
final_url() {
    if have curl; then
        curl -fsSL -o /dev/null -w '%{url_effective}' "$1" || fail "could not reach $1"
    elif have wget; then
        # Do not follow the redirect: its Location header is the answer.
        { wget -q -S --max-redirect=0 -O /dev/null "$1" 2>&1 || true; } |
            sed -n 's/^ *[Ll]ocation: *//p' | head -n 1 | tr -d '\r'
    else
        fail "curl or wget is required to download files"
    fi
}

# detect_target: prints the Rust target triple of this machine, or fails for unsupported ones.
detect_target() {
    os=$(uname -s)
    machine=$(uname -m)
    case "$os" in
        Darwin)
            case "$machine" in
                arm64 | aarch64) arch=aarch64 ;;
                x86_64 | amd64)
                    arch=x86_64
                    # A shell running under Rosetta reports x86_64 on an Apple Silicon Mac.
                    if [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ]; then
                        arch=aarch64
                    fi
                    ;;
                *) fail "unsupported architecture on macOS: $machine" ;;
            esac
            printf '%s-apple-darwin\n' "$arch"
            ;;
        Linux)
            case "$machine" in
                x86_64 | amd64) arch=x86_64 ;;
                aarch64 | arm64) arch=aarch64 ;;
                *) fail "unsupported architecture on Linux: $machine (supported: x86_64, aarch64)" ;;
            esac
            if have ldd && ldd --version 2>&1 | grep -qi musl; then
                fail "this Linux uses musl (for example Alpine), and the binaries need glibc; build from source with: cargo install --git https://github.com/gustavodomenico/inflexible inflexible-cli"
            fi
            printf '%s-unknown-linux-gnu\n' "$arch"
            ;;
        MINGW* | MSYS* | CYGWIN* | Windows_NT)
            fail "on Windows, download the .zip from $RELEASES_URL"
            ;;
        *)
            fail "unsupported system: $os (supported: macOS and Linux)"
            ;;
    esac
}

# sha256_of FILE: prints the SHA-256 of a file as lowercase hex.
sha256_of() {
    if have sha256sum; then
        sha256sum "$1" | awk '{ print $1 }'
    elif have shasum; then
        shasum -a 256 "$1" | awk '{ print $1 }'
    else
        fail "sha256sum or shasum is required to verify the download"
    fi
}

# expected_sha256 SUMS_FILE ARCHIVE_NAME: prints the hash listed for the archive.
expected_sha256() {
    awk -v name="$2" '$2 == name || $2 == "*" name { print $1; exit }' "$1"
}

main() {
    target=$(detect_target)

    # Fail before downloading anything when a tool needed later is missing.
    have curl || have wget || fail "curl or wget is required to download files"
    have tar || fail "tar is required to unpack the download"
    have sha256sum || have shasum || fail "sha256sum or shasum is required to verify the download"

    version=${INFLEXIBLE_VERSION:-}
    version=${version#v}
    if [ -z "$version" ]; then
        latest=$(final_url "$RELEASES_URL/latest")
        case "$latest" in
            */tag/v*) version=${latest##*/tag/v} ;;
            *) fail "could not find the latest release at $RELEASES_URL (is there one yet?)" ;;
        esac
    fi
    case "$version" in
        *[!0-9A-Za-z.+-]* | '') fail "invalid version: $version" ;;
    esac

    install_dir=${INFLEXIBLE_INSTALL_DIR:-${HOME:?HOME is not set}/.local/bin}
    name="inflexible-$version-$target"
    archive="$name.tar.gz"
    base="$RELEASES_URL/download/v$version"

    work=$(mktemp -d "${TMPDIR:-/tmp}/inflexible-install.XXXXXX") || fail "could not create a temporary folder"
    # The binary is staged beside its final name; a failure before the rename removes it too.
    staged="$install_dir/.inflexible.$$"
    trap 'rm -rf "$work"; rm -f "$staged"' EXIT
    trap 'exit 1' INT TERM HUP

    say "installing inflexible $version for $target"
    download "$base/$archive" "$work/$archive"
    download "$base/SHA256SUMS" "$work/SHA256SUMS"

    expected=$(expected_sha256 "$work/SHA256SUMS" "$archive")
    [ -n "$expected" ] || fail "SHA256SUMS has no entry for $archive"
    actual=$(sha256_of "$work/$archive")
    [ -n "$actual" ] || fail "could not compute the SHA-256 of $archive"
    if [ "$actual" != "$expected" ]; then
        fail "checksum mismatch for $archive (expected $expected, got $actual); nothing was installed"
    fi
    say "checksum ok"

    tar -xzf "$work/$archive" -C "$work" || fail "could not unpack $archive"
    [ -f "$work/$name/inflexible" ] || fail "$archive does not contain $name/inflexible"

    mkdir -p "$install_dir" || fail "could not create $install_dir (set INFLEXIBLE_INSTALL_DIR to another folder)"
    [ -w "$install_dir" ] || fail "$install_dir is not writable (set INFLEXIBLE_INSTALL_DIR to another folder)"
    # Copy beside the final name and rename, so a running inflexible is never half replaced.
    cp "$work/$name/inflexible" "$staged" || fail "could not copy the binary into $install_dir"
    chmod 755 "$staged" || fail "could not make $staged executable"
    mv -f "$staged" "$install_dir/inflexible" || fail "could not replace $install_dir/inflexible"

    if ! installed=$("$install_dir/inflexible" --version 2>&1); then
        fail "installed $install_dir/inflexible, but it does not run on this system: $installed"
    fi
    say "installed $installed to $install_dir/inflexible"
    case ":$PATH:" in
        *":$install_dir:"*) ;;
        *)
            say "warning: $install_dir is not on your PATH. Add it, for example:"
            say "    export PATH=\"$install_dir:\$PATH\""
            ;;
    esac
}

main "$@"
