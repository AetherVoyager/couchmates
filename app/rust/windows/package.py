"""Package a locked x86_64-pc-windows-msvc release build. Requires Python 3.11+."""
import ctypes
import hashlib
import json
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
# Same x64 loader as app/ui/windows/CMakeLists.txt. The pinned mpv imports
# vulkan-1.dll even when the active player backend doesn't use Vulkan.
VULKAN = "1.4.357.0"
VULKAN_SHA256 = "a14672efed15aafc7f5a16572d35cd3a3416eadf670aeee3cdf50ee32d5fbf83"


def sha256(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def unpack(archive, digest, bundle, members, licenses=False):
    if sha256(archive) != digest:
        raise ValueError(f"SHA-256 mismatch for {archive.name}")
    with ZipFile(archive) as z:
        for source, dest in members.items():
            with z.open(source) as src, (bundle / dest).open("wb") as dst:
                shutil.copyfileobj(src, dst)
        if licenses:
            z.extractall(bundle, [n for n in z.namelist() if n.startswith("licenses/")])


def stage_native(work, bundle):
    windows = json.loads((UI / "mpv-build.lock.json").read_text())["artifacts"]["windows"]
    x64 = windows["assets"]["x86_64"]
    tag = windows["assetBase"].rsplit("/", 1)[1]
    subprocess.run(["gh", "release", "download", tag, "--repo", "AetherVoyager/couchmates",
                    "--pattern", x64["asset"], "--dir", work], check=True)
    unpack(work / x64["asset"], x64["checksum"], bundle, {"libmpv-2.dll": "libmpv-2.dll"}, licenses=True)

    url = f"https://sdk.lunarg.com/sdk/download/{VULKAN}/windows/vulkan-runtime-components.zip"
    vulkan = work / "vulkan.zip"
    subprocess.run(["curl", "--fail", "--location", "--retry", "3", "--user-agent", "curl/8.4.0",
                    "--output", vulkan, url], check=True)
    components = f"VulkanRT-X64-{VULKAN}-Components"
    unpack(vulkan, VULKAN_SHA256, bundle, {
        f"{components}/x64/vulkan-1.dll": "vulkan-1.dll",
        f"{components}/VulkanRT-License.txt": "VulkanRT-License.txt",
    })


def verify_native(bundle):
    # Run in a child process so Windows releases both DLLs before cleanup.
    with os.add_dll_directory(str(bundle)):
        ctypes.CDLL(str(bundle / "vulkan-1.dll"))
        mpv = ctypes.CDLL(str(bundle / "libmpv-2.dll"))
        mpv.mpv_client_api_version.restype = ctypes.c_ulong
        if mpv.mpv_client_api_version() >> 16 != 2:
            raise RuntimeError("Expected libmpv API major 2")
        for symbol in ("mpv_create", "mpv_initialize", "mpv_set_option_string",
                       "mpv_observe_property", "mpv_command_async", "mpv_wait_event",
                       "mpv_terminate_destroy", "mpv_render_context_create",
                       "mpv_render_context_update", "mpv_render_context_render", "mpv_render_context_free"):
            getattr(mpv, symbol)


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
        sums = work / "SHA256SUMS.txt"
        sums.write_text("".join(f"{sha256(p)}  {p.name}\n" for p in (setup, portable)), encoding="ascii")
        for artifact in (portable, setup, sums):
            artifact.replace(OUT / artifact.name)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--verify":
        verify_native(Path(sys.argv[2]))
    else:
        package()
