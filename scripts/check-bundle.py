"""Verify console payload consistency without launching an app or opening a device."""
from hashlib import sha256
from pathlib import Path
import plistlib
import re
import sys
from zipfile import ZipFile

root = Path(__file__).resolve().parents[1]
folder = root / "packaging/console"
# A desktop patch can ship the exact same verified console helpers.
version = (root / "companion/VERSION").read_text().strip()
desktop = re.search(r'^version = "([^"]+)"', (root / "Cargo.toml").read_text(), re.M)[1]
def check(ok, message):
    if not ok:
        raise SystemExit(message)

manifest = {}
for line in (folder / "SHA256SUMS.txt").read_text().splitlines():
    digest, name = line.split()
    check(sha256((folder / name).read_bytes()).hexdigest() == digest, f"Stale checksum for {name}")
    manifest[name] = digest
service = (folder / "OrbitDrive.nso").read_bytes()
check("OrbitDrive.nso" in manifest and service[:4] == b"NSO0", "Missing OrbitDrive")
helpers = {}
for model in (1, 2):
    name = f"Orbit-Switch{model}.nro"
    data = (folder / name).read_bytes()
    check(name in manifest and data[16:20] == b"NRO0", f"Invalid {name}")
    check(data.count(service) == model - 1, f"Service mismatch in {name}")
    check(f"Orbit - Switch {model}\0".encode() in data, f"Model mismatch in {name}")
    helpers["Orbit.app/Contents/Resources/Orbit/" + name] = data
print("Verified helpers and embedded service", version)

for archive in sys.argv[1:]:
    with ZipFile(archive) as bundle:
        check(bundle.testzip() is None, "Damaged archive")
        info = plistlib.loads(bundle.read("Orbit.app/Contents/Info.plist"))
        check(info["CFBundleShortVersionString"] == desktop, "Desktop version mismatch")
        check(info.get("NSLocalNetworkUsageDescription"), "Missing Local Network explanation")
        paths = [p for p in bundle.namelist() if p.lower().endswith(
            (".nro", ".nso", ".key", "pairing.bin", "receipt.bin", "directory.bin", "undone.bin"))]
        check(sorted(paths) == sorted(helpers), "Unexpected or missing console files")
        for name, data in helpers.items():
            check(bundle.read(name) == data, f"Stale resource {name}")
        app = bundle.read("Orbit.app/Contents/MacOS/Orbit")
        nro = helpers["Orbit.app/Contents/Resources/Orbit/Orbit-Switch2.nro"]
        check(nro in app and app.count(service) > app.count(nro), "Stale setup payload")
        print(Path(archive).name, "verified", "macOS", info["LSMinimumSystemVersion"],
              "embedded NRO copies in executable", app.count(nro))
