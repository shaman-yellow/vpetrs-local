"""Mirror AppPaths::resolve_content_root in VPetRS v1.9.0."""
from pathlib import Path
import os, subprocess, sys, tomllib

home = Path.home()
root = home / ".local/share/vpet-try"
data = root / "data"
default = data / "content/0000_core"

def core_root():
    cfg = root / "config.toml"
    settings = tomllib.loads(cfg.read_text()) if cfg.is_file() else {}
    raw = settings.get("app", {}).get("content_root", "~/.local/share/vpet-rs/content/0000_core")
    first = Path(raw).expanduser()
    if not first.is_absolute():
        first = root / first
    return next((p for p in (first, default, Path("/usr/share/vpet-rs/content/0000_core"),
        Path("/usr/local/share/vpet-rs/content/0000_core"),
        home / "Documents/VPet/VPet-Simulator.Windows/mod/0000_core") if p.exists()), first)

def show(label, p):
    real = p.resolve()
    size = "missing"
    if real.exists():
        du = subprocess.run(["du", "-sh", "--", str(real)], capture_output=True, text=True)
        size = du.stdout.partition("\t")[0] if not du.returncode else "unknown"
    print(f"{label:23} {size:>8}  {p}")
    if real != p:
        print(" " * 34 + "-> " + str(real))

if __name__ == "__main__":
    core = core_root()
    if sys.argv[1:] == ["--core"]:
        print(core)
    else:
        repo = Path(__file__).resolve().parents[2]
        print("Disk usage (nested totals overlap; directory symlinks inside each tree are not followed)")
        for label, path in [
            ("Fork incl. history", repo), ("Git metadata", repo / ".git"),
            ("Runtime binary", root / "vpet-rs"), ("Config", root / "config.toml"),
            ("Resolved core pack", core), ("Loris pet assets", core / "pet/vup"),
            ("Core setup target", default), ("Mod links and data", data / "mods"),
            ("SteamCMD and batches", root / "workshop-five"), ("Saves", data / "saves"),
            ("Cargo build cache", root / "build-menu")]:
            show(label, path)
        if not (core / "info.lps").is_file():
            print("Warning: resolved core lacks info.lps. Check [app].content_root.")
