"""Install the official Workshop package using the shared SteamCMD setup."""
import fcntl
import subprocess
import tarfile
import argparse
import os
from pathlib import Path
import tempfile

os.environ.setdefault("VPET_MANAGER_SELF", __file__)
from workshop import libraries, state, data, fields, packs, fetch

ITEM = "3861626355"
LINK = data / "fisher-local"
GROUPS = {**{action + suffix: ("Fisher_" + action, phase)
             for action in ("Wait", "Reel")
             for suffix, phase in zip("ABC", ("A_Start", "B_Loop", "C_End"))},
          "Land": ("Fisher_Land", "Single"), "Miss": ("Fisher_Miss", "Single")}


def find_root(base):
    for folder in [base, base / "pet/vup", *base.glob("*/pet/vup"),
                   *base.glob("VPet.Plugin.Fisher/*/pet/vup")]:
        if (folder / "FisherWaitA").is_dir():
            return folder.resolve()
    raise ValueError("Missing FisherWaitA under " + str(base))


def validate(root):
    total = 0
    for suffix, (name, phase) in GROUPS.items():
        d = root / ("Fisher" + suffix)
        meta = d / "info.lps"
        if d.is_symlink() or meta.is_symlink() or not meta.is_file():
            raise ValueError("Missing or linked metadata: " + str(meta))
        lines = [s.strip() for s in meta.read_text(encoding="utf-8-sig").splitlines()
                 if s.strip() and not s.strip().startswith("//")]
        row = fields(lines[0]) if len(lines) == 1 else {}
        if (row.get("pnganimation") != name or row.get("graph", "").lower() != "common"
                or row.get("animat", "").lower() != phase.lower() or "path" in row):
            raise ValueError("Unexpected action metadata: " + str(meta))
        frames = [f for f in d.iterdir() if f.suffix.lower() == ".png"]
        if not frames:
            raise ValueError("No frames: " + str(d))
        for f in frames:
            if f.is_symlink() or not f.is_file():
                raise ValueError("Invalid frame: " + str(f))
            with f.open("rb") as src:
                if src.read(8) != b"\x89PNG\r\n\x1a\n":
                    raise ValueError("Not a PNG: " + str(f))
        total += len(frames)
    print(f"Fisher: 8 clips, {total} frames in {root}")


def download(login):
    state.mkdir(parents=True, exist_ok=True)
    with (state / "lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        # Register in this short-lived process only. Keep mods install/all separate.
        packs["fisher"] = ITEM
        location = fetch(["fisher"], login).get("fisher")
        if location is None:
            raise ValueError("SteamCMD failed. Retry with fisher install --login.")
        return location


def main():
    p = argparse.ArgumentParser()
    p.add_argument("action", choices=["enable", "disable", "status", "install", "update"], nargs="?", default="status")
    p.add_argument("folder", type=Path, nargs="?")
    p.add_argument("--login", action="store_true", help="Use interactive Steam login")
    a = p.parse_args()
    if a.login and a.action not in ("install","update"):
        p.error("--login requires install or update")
    if a.folder and a.action != "enable":
        p.error("Only enable accepts a folder.")
    if LINK.exists() and not LINK.is_symlink():
        raise ValueError("Unmanaged path: " + str(LINK))
    if a.action == "disable":
        LINK.unlink(missing_ok=True)
        print("Fisher disabled. Original files and journal retained.")
        return
    if a.action == "status":
        if LINK.is_symlink():
            validate(LINK.resolve(strict=True))
        else:
            print("Fisher disabled.")
        return
    locations = [a.folder.expanduser()] if a.folder else [
        LINK, *(d / ITEM for d in libraries()),
        *state.glob("batch-*/steamapps/workshop/content/1920960/" + ITEM)]
    if a.action == "update":
        locations = []
    def candidates():
        yield from locations
        if a.action in ("install", "update"):
            yield download(a.login)
    for location in candidates():
        if not location.is_dir():
            continue
        try:
            folder = find_root(location)
            validate(folder)
        except (ValueError, OSError) as e:
            print(e)
            continue
        data.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=data) as tmp:
            new = Path(tmp) / "pack"
            new.symlink_to(folder, target_is_directory=True)
            new.replace(LINK)
        return
    raise ValueError("No valid pack. Run vpet-try.sh fisher install --login.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.SubprocessError, tarfile.TarError) as exc:
        raise SystemExit(str(exc))
