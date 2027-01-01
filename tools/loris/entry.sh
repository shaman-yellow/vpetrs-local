#!/usr/bin/env bash
# Loris bootstrap v1
set -Eeuo pipefail
umask 077
fail() { echo "Error: $*" >&2; exit 1; }
(( EUID != 0 )) || fail "Run as your desktop user."
project="${VPET_DEV_DIR:-$HOME/Projects/vpetrs-local}"
default_origin=''
origin=${VPET_REPO:-$default_origin}
branch=${VPET_BRANCH:-local/loris}
action=${1:-start}
[[ $project == /* ]] || fail "VPET_DEV_DIR must be absolute."
manager="$project/tools/loris/manage.sh"
prereqs() {
    if command -v pacman >/dev/null; then
        local missing=() p
        for p in git openssh base-devel wayland fontconfig dbus python curl; do
            if ! pacman -Qq "$p" >/dev/null 2>&1; then missing+=("$p"); fi
        done
        if ! command -v cargo >/dev/null; then missing+=(rust); fi
        if ((${#missing[@]})); then
            [[ -t 0 ]] || fail "Run vpet-try.sh install in a terminal to install: ${missing[*]}"
            sudo pacman -S --needed "${missing[@]}"
        fi
    fi
    if command -v rustup >/dev/null && ! rustc -V >/dev/null 2>&1; then
        rustup toolchain install stable --profile minimal
        export RUSTUP_TOOLCHAIN=stable
    fi
    for p in git python3 cargo rustc; do command -v "$p" >/dev/null || fail "Missing $p"; done
}
if [[ $action == bind ]]; then
    url=$(git -C "$project" remote get-url origin) || fail "Create origin first."
    [[ $url =~ ^(git@github\.com:|https://github\.com/|ssh://git@github\.com/)[a-zA-Z0-9_.-]+/[a-zA-Z0-9_.-]+$ ]] || fail "Expected a GitHub SSH or HTTPS URL without credentials."
    template="$project/tools/loris/entry.sh"
    entry="$HOME/.vim/others/vpet-try.sh"
    [[ -f "$template" && -f "$entry" && ! -L $entry ]] || fail "Launcher or template missing."
    grep -qx '# Loris bootstrap v1' "$entry" || fail "Unmanaged launcher."
    tmp=$(mktemp "$entry.XXXXXX")
    trap 'rm -f -- "$tmp"' EXIT
    sed "s|^default_origin=.*|default_origin='$url'|" "$template" > "$tmp"
    bash -n "$tmp"
    chmod 700 "$tmp"
    mv -fT "$tmp" "$entry"
    echo "Launcher bound to $url. No keys or tokens copied."
    exit 0
fi
if [[ ! -f $manager ]]; then
    case $action in start|install|update|upgrade) ;; *) fail "Run install first." ;; esac
    [[ ! -e $project && ! -L $project ]] || fail "Existing path is not a Loris checkout: $project"
    [[ -n $origin ]] || fail "Provide VPET_REPO or use a launcher prepared with bind."
    prereqs
    parent=$(dirname "$project")
    mkdir -p "$parent"
    temp=$(mktemp -d "$parent/.loris-clone.XXXXXXXX")
    trap 'rm -rf -- "$temp"' EXIT
    git clone --origin origin --branch "$branch" -- "$origin" "$temp/src"
    [[ -f "$temp/src/tools/loris/manage.sh" && -f "$temp/src/Cargo.lock" ]] || fail "Wrong repository or branch."
    git -C "$temp/src" remote add upstream https://github.com/kouzen-neo/vpetrs.git
    mv -T "$temp/src" "$project"
    rmdir "$temp"
    trap - EXIT
    if [[ $action == update || $action == upgrade ]]; then set -- install; action=install; fi
elif [[ $action == install || ( $action == start && ! -x $HOME/.local/share/vpet-try/vpet-rs ) ]]; then
    prereqs
fi
if [[ $action == update || $action == upgrade ]]; then
    [[ $(git -C "$project" branch --show-current) == "$branch" ]] || fail "Expected branch $branch."
    [[ -z $(git -C "$project" status --porcelain --untracked-files=normal) ]] || fail "Local changes found. Commit them first or use dev deploy."
    git -C "$project" fetch origin "refs/heads/$branch"
    git -C "$project" merge-base --is-ancestor HEAD FETCH_HEAD || fail "Not a fast-forward. Inspect dev status."
    git -C "$project" merge --ff-only FETCH_HEAD
    set -- dev deploy
fi
exec bash "$manager" "$@"
