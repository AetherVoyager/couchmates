"""Package a locked x86_64-pc-windows-msvc release build. Requires Python 3.11+."""
import ctypes
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib
from zipfile import ZipFile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
UI = ROOT / "app/ui"
TARGET = ROOT / "target"
OUT = TARGET / "windows-preview"
EXE = "couchmates-desktop.exe"
MPV_VERSION = "0.42.0"
MPV_SHA256 = "b99e0d183024ae479d1b36a93fa262c0297dfb025b99715b98da377ffb6c2913"


def sha256(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def unpack_mpv(archive, bundle):
    if sha256(archive) != MPV_SHA256:
        raise ValueError(f"SHA-256 mismatch for {archive.name}")
    with ZipFile(archive) as z:
        for source, dest in (("libmpv-2.dll", "libmpv-2.dll"), ("LICENSE.GPL", "libmpv-LICENSE.GPL")):
            with z.open(source) as src, (bundle / dest).open("wb") as dst:
                shutil.copyfileobj(src, dst)


def stage_native(work, bundle):
    asset = f"libmpv-v{MPV_VERSION}-x86_64-w64-mingw32-gpl.zip"
    url = f"https://github.com/mpv-player/mpv/releases/download/v{MPV_VERSION}/{asset}"
    subprocess.run(["curl.exe", "--fail", "--location", "--retry", "3",
                    "--output", work / asset, url], check=True)
    unpack_mpv(work / asset, bundle)


def verify_files(bundle):
    for name in (EXE, "app_icon.ico", "libmpv-2.dll", "libmpv-LICENSE.GPL", "LICENSE", "BricolageGrotesque-OFL.txt"):
        path = bundle / name
        if not path.is_file() or not path.stat().st_size:
            raise ValueError(f"Missing or empty preview file: {name}")


def verify_native(bundle):
    verify_files(bundle)
    # Use a child process so Windows releases the DLL before cleanup.
    with os.add_dll_directory(str(bundle)):
        mpv = ctypes.CDLL(str(bundle / "libmpv-2.dll"))
        mpv.mpv_client_api_version.restype = ctypes.c_ulong
        if mpv.mpv_client_api_version() != (2 << 16 | 6):
            raise RuntimeError("Expected libmpv API 2.6")
        for symbol in ("mpv_create", "mpv_initialize", "mpv_set_option_string",
                       "mpv_observe_property", "mpv_command_async", "mpv_wait_event",
                       "mpv_terminate_destroy", "mpv_render_context_create",
                       "mpv_render_context_update", "mpv_render_context_render", "mpv_render_context_free"):
            getattr(mpv, symbol)


def report_sizes(bundle, setup, portable):
    sizes = [(p.name, p.stat().st_size) for p in (setup, portable, bundle / EXE, bundle / "libmpv-2.dll")]
    sizes.append(("Unpacked portable app", sum(p.stat().st_size for p in bundle.rglob("*") if p.is_file())))
    rows = ["| Windows preview | MiB | Bytes |", "| --- | ---: | ---: |"]
    rows.extend(f"| {name} | {size / 2**20:.2f} | {size:,} |" for name, size in sizes)
    table = "\n".join(rows)
    print(table)
    if summary := os.getenv("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as output:
            print(table, file=output)


def package():
    version = tomllib.loads((HERE.parent / "Cargo.toml").read_text())["package"]["version"]
    compiler = shutil.which("ISCC") or Path(os.environ["ProgramFiles(x86)"]) / "Inno Setup 6/ISCC.exe"
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=OUT) as directory:
        work = Path(directory)
        bundle = work / "bundle"
        bundle.mkdir()
        shutil.copy2(TARGET / "x86_64-pc-windows-msvc/release" / EXE, bundle)
        shutil.copy2(UI / "windows/runner/resources/app_icon.ico", bundle)
        shutil.copy2(ROOT / "LICENSE", bundle)
        shutil.copy2(UI / "assets/licenses/BricolageGrotesque-OFL.txt", bundle)
        stage_native(work, bundle)
        subprocess.run([sys.executable, __file__, "--verify", bundle], check=True)

        portable = work / "couchmates-rust-windows-x64-portable.7z"
        setup = work / "couchmates-rust-windows-setup.exe"
        subprocess.run(["7z", "a", "-mx=7", portable, "*"], cwd=bundle, check=True)
        subprocess.run(["7z", "t", portable], check=True)
        subprocess.run([compiler, f"/O{work}", f"/DVersion={version}", f"/DBundle={bundle}",
                        HERE / "preview.iss"], check=True)
        report_sizes(bundle, setup, portable)
        sums = work / "SHA256SUMS.txt"
        sums.write_text("".join(f"{sha256(p)}  {p.name}\n" for p in (setup, portable)), encoding="ascii")
        for artifact in (portable, setup, sums):
            artifact.replace(OUT / artifact.name)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--verify":
        verify_native(Path(sys.argv[2]))
    else:
        package()
