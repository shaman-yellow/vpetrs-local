#!/usr/bin/env bash
set -Eeuo pipefail
umask 077
fail() { echo "Error: $*" >&2; exit 1; }
(( EUID != 0 )) || fail "Run as your desktop user."
here=$(dirname "$(realpath -- "${BASH_SOURCE[0]}")")
src=$(realpath "$here/../..")
root="$HOME/.local/share/vpet-try"
bin="$root/vpet-rs"
log="$root/session.log"
export VPET_DATA_DIR="$root/data" VPET_CONFIG="$root/config.toml"
export VPET_RUNTIME_DIR="$root/run" VPET_SOCKET="$root/run/control.sock" VPET_LOCK="$root/run/app.lock"
export PYTHONDONTWRITEBYTECODE=1
jobs=${VPET_JOBS:-4}
action=${1:-start}
shift || :
running() { [[ -x $bin ]] && timeout 4 "$bin" ctl status >/dev/null 2>&1; }
stop_pet() {
    if running; then timeout 10 "$bin" ctl quit || fail "Quit failed."; fi
    flock -w 15 "$VPET_LOCK" true || fail "Pet is busy."
}
build_local() {
    [[ $jobs =~ ^[1-9][0-9]*$ ]] || fail "Invalid VPET_JOBS."
    [[ -f $src/Cargo.lock && -f $src/crates/app/src/app_loop.rs ]] || fail "Incomplete local checkout."
    (
        cd "$src"
        cargo test --release --locked -p vpet-core --lib -j "$jobs" --target-dir "$root/build-menu"
        cargo test --release --locked -p vpet-render --lib -j "$jobs" --target-dir "$root/build-menu" menu::tests::readable_cards
        cargo test --release --locked -p vpet-app --bin vpet-rs -j "$jobs" --target-dir "$root/build-menu" fishing
        cargo build --release --locked -p vpet-app -j "$jobs" --target-dir "$root/build-menu"
    )
    candidate="$root/build-menu/release/vpet-rs"
    "$candidate" --version
}
launch_pet() {
    export VPET_PANTRY="$(cat leisure.pantry 2>/dev/null || echo off)"
    export VPET_LEISURE="$(cat leisure.mode 2>/dev/null || echo off)"
    nohup "$bin" --backend wayland </dev/null >"$log" 2>&1 9>&- &
    local pid=$!
    for ((i=0; i<120; i++)); do
        kill -0 "$pid" 2>/dev/null || { tail -n 30 "$log" >&2; return 1; }
        if running; then
            echo "Ready on Wayland. Log: $log"
            if command -v notify-send >/dev/null; then notify-send VPetRS "Ready on Wayland" || :; fi
            return 0
        fi
        sleep .25
    done
    echo "Still starting, PID $pid. Check status and log." >&2
    return 2
}
case "$action" in
    paths) exec python3 "$here/layout.py" ;;
    fisher)
        python3 "$here/fisher.py" "$@"
        case ${1:-status} in install|update|enable|disable) if running; then action=restart; else exit 0; fi ;; *) exit 0 ;; esac ;;
    mods)
        export VPET_MANAGER_SELF="$here/manage.sh"
        exec python3 "$here/workshop.py" "$@" ;;
    dev)
        case ${1:-status} in
            status) git -C "$src" status --short --branch; git -C "$src" diff --stat; exit ;;
            build|deploy) action=$1 ;;
            init) echo "Already using $src"; exit ;;
            *) fail "Use dev status, dev build or dev deploy." ;;
        esac ;;
    upgrade|update) exec bash "$here/entry.sh" "$action" ;;
    check|version) echo "Source: $src"; exec "$bin" --version ;;
    rollback) fail "No automatic save rollback. Select the intended source revision and use dev deploy." ;;
    autoplay)
        option=${1:-status}
        pantry=$(cat "$root/leisure.pantry" 2>/dev/null || echo off)
        case ${2:-} in
            --snacks) pantry=on ;;
            --no-snacks) pantry=off ;;
            "") ;;
            *) fail "Use --snacks or --no-snacks." ;;
        esac
        case $option in
            status)
                echo "Leisure: $(cat "$root/leisure.mode" 2>/dev/null || echo off)"
                echo "Backpack snacks: $(cat "$root/leisure.pantry" 2>/dev/null || echo off)"
                grep '^Leisure:' "$log" 2>/dev/null | tail -12 || :
                exit 0 ;;
            on|fast|off) ;;
            *) fail "Use autoplay on|fast|off|status." ;;
        esac ;;
    help|-h|--help)
        echo 'vpet-try.sh start | restart | status | stop | log | paths | check | ctl ...'
        echo 'install | bind | update (origin, fast-forward only) | dev status | dev build | dev deploy'
        echo 'autoplay on|fast|off|status [--snacks|--no-snacks]'
        echo 'mods status|scan|install|add|remove|set|update|sync|off [packs] [--login|--offline]'
        echo 'fisher install|update [--login] | status | enable [local-pack] | disable'
        exit ;;
    log) exec tail -80 "$log" ;;
    install|start|restart) ;;
    stop|quit) exec "$bin" ctl quit ;;
    ctl) exec "$bin" ctl "$@" ;;
    *) exec "$bin" ctl "$action" "$@" ;;
esac
mkdir -p "$root/run" "$root/tmp" "$VPET_DATA_DIR"
cd "$root"
exec 9>"$root/setup.lock"
flock -n 9 || fail "Another setup is running."
export TMPDIR="$root/tmp" GIT_TERMINAL_PROMPT=0 CARGO_NET_RETRY=4
if [[ $action == build ]]; then build_local; echo "Built only: $candidate"; exit; fi
if [[ $action != install ]]; then [[ -n ${WAYLAND_DISPLAY:-} ]] || fail "Run inside Wayland."; fi
if [[ $action == start ]] && running; then exec "$bin" ctl show; fi
if [[ ! -x $bin ]]; then
    [[ $action == install || $action == start ]] || fail "Run install first."
    [[ ! -e $bin && ! -L $bin ]] || fail "Unexpected file at $bin"
    build_local
    staged=$(mktemp "$root/tmp/new.XXXXXXXX")
    install -m700 "$candidate" "$staged"
    mv -fT "$staged" "$bin"
fi
if [[ ! -e $VPET_CONFIG && ! -L $VPET_CONFIG ]]; then "$bin" init-config; fi
core=$(python3 "$here/layout.py" --core)
if [[ ! -f "$core/info.lps" ]]; then
    args=()
    [[ -z ${VPET_CORE_SRC:-} ]] || args=(--from "$(realpath "$VPET_CORE_SRC")")
    "$bin" setup-assets "${args[@]}"
    core=$(python3 "$here/layout.py" --core)
    [[ -f $core/info.lps ]] || fail "Check content_root in $VPET_CONFIG."
fi
case $action in
    install) echo "Installed: $bin"; exit 0 ;;
    deploy)
        build_local
        stage=$(mktemp -d "$root/tmp/deploy.XXXXXXXX")
        install -m700 "$candidate" "$stage/new"
        ln "$bin" "$stage/previous"
        live=no
        if running; then live=yes; fi
        stop_pet
        mv -fT "$stage/new" "$bin"
        if launch_pet; then
            rm "$stage/previous"; rmdir "$stage"; exit 0
        else
            rc=$?
            if [[ $rc == 1 ]] && flock -n "$VPET_LOCK" true; then
                mv -fT "$stage/previous" "$bin"
                rmdir "$stage"
                echo "Previous executable restored." >&2
                if [[ $live == yes ]]; then launch_pet || :; fi
            else echo "Previous executable retained at $stage/previous" >&2; fi
            exit "$rc"
        fi ;;
    restart) stop_pet ;;
    autoplay) stop_pet; echo "$option" >leisure.mode; echo "$pantry" >leisure.pantry ;;
esac
launch_pet
