"""Exercise the installed application's updater on an isolated packaging runner."""

import getpass
import hashlib
import http.server
import io
import json
import os
import pathlib
import subprocess
import sys
import tarfile
import tempfile
import threading
import time

WINDOWS = sys.platform == "win32"
TARGET = "x86_64-pc-windows-msvc" if WINDOWS else "x86_64-unknown-linux-gnu"
TEST = "ui::updates::smoke::install_and_restart"


def run(*args, **kwargs):
    return subprocess.run(args, check=True, text=True, **kwargs)


def build_test_executable():
    cargo = subprocess.run(
        ("cargo", "+stable", "test", "--locked", "--release", "--target", TARGET,
         "--no-run", "--message-format=json"),
        stdout=subprocess.PIPE, text=True,
    )
    executable = None
    for line in cargo.stdout.splitlines():
        message = json.loads(line)
        if message["reason"] == "compiler-message":
            rendered = message["message"].get("rendered")
            if rendered:
                print(rendered, file=sys.stderr, end="")
        if (message["reason"] == "compiler-artifact"
                and message["target"]["name"] == "clipo"
                and message["profile"]["test"] and message["executable"]):
            executable = pathlib.Path(message["executable"])
    cargo.check_returncode()
    if not executable:
        raise RuntimeError("Cargo did not report the Clipo test executable")
    return executable


def package(executable, output, version):
    output.mkdir(parents=True, exist_ok=True)
    if WINDOWS:
        nsis = pathlib.Path(os.environ["ProgramFiles(x86)"]) / "NSIS/makensis.exe"
        installer = output / f"Clipo-{version}-windows-amd64.exe"
        run(nsis, "/WX", f"/DAPP_BINARY={executable}", f"/DAPP_VERSION={version}",
            f"/DOUTPUT_FILE={installer}", "packaging/windows/installer.nsi")
    else:
        installer = output / f"clipo_{version}_amd64.deb"
        run("bash", "packaging/linux/package.sh", executable, output, version)
    return installer


def verify_version(executable, version, digest):
    if WINDOWS:
        import winreg
        with winreg.OpenKey(
            winreg.HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Clipo",
        ) as key:
            actual = winreg.QueryValueEx(key, "DisplayVersion")[0]
    else:
        actual = run("dpkg-query", "-W", "-f=${Version}", "clipo",
                     capture_output=True).stdout
    if actual != version or hashlib.sha256(executable.read_bytes()).hexdigest() != digest:
        raise RuntimeError(f"Expected installed Clipo {version}, found {actual}")


def verify_windows_startup(expected_command):
    import winreg
    try:
        with winreg.OpenKey(
            winreg.HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Run",
        ) as key:
            actual = winreg.QueryValueEx(key, "Clipo")[0]
    except FileNotFoundError:
        actual = None
    if actual != expected_command:
        raise RuntimeError(f"Expected Clipo startup command {expected_command!r}, found {actual!r}")


def packaged_digest(executable, installer):
    if WINDOWS:
        return hashlib.sha256(executable.read_bytes()).hexdigest()
    archive = subprocess.check_output(("dpkg-deb", "--fsys-tarfile", installer))
    with tarfile.open(fileobj=io.BytesIO(archive)) as contents:
        return hashlib.sha256(contents.extractfile("./usr/bin/clipo").read()).hexdigest()


def smoke(executable, root, installed_version):
    major, minor, patch = map(int, installed_version.split("."))
    version = f"{major}.{minor}.{patch + 1}"
    server_root = root / "server"
    original = package(executable, root, installed_version)
    replacement = root / executable.name
    if WINDOWS:
        replacement.write_bytes(executable.read_bytes() + b"Clipo update candidate")
    else:
        identifier = root / "version"
        identifier.write_text(version, encoding="utf-8")
        run("objcopy", "--add-section", f".clipo_update_fixture={identifier}",
            executable, replacement)
    candidate = package(replacement, server_root / "download" / f"v{version}", version)
    candidate_bytes = candidate.read_bytes()
    release = {
        "tag_name": f"v{version}",
        "draft": False,
        "prerelease": False,
        "assets": [{
            "name": candidate.name,
            "state": "uploaded",
            "size": len(candidate_bytes),
            "digest": f"sha256:{hashlib.sha256(candidate_bytes).hexdigest()}",
        }],
    }
    (server_root / "latest").write_text(json.dumps(release), encoding="utf-8")
    if WINDOWS:
        install_dir = root / "Clipo update test"
        subprocess.run(f'"{original}" /S /D={install_dir}', check=True)
        installed = install_dir / "Clipo.exe"
    else:
        run("sudo", "apt-get", "install", "--reinstall", "-y", "--", original)
        installed = pathlib.Path("/usr/bin/clipo")

    verify_version(installed, installed_version, packaged_digest(executable, original))
    marker = root / "relaunched"
    os.chdir(server_root)
    with http.server.ThreadingHTTPServer(
        ("127.0.0.1", 0), http.server.SimpleHTTPRequestHandler,
    ) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            env = os.environ.copy()
            env["CLIPO_UPDATE_TEST_ORIGIN"] = f"http://127.0.0.1:{server.server_port}"
            env["CLIPO_UPDATE_TEST_MARKER"] = str(marker)
            with subprocess.Popen(
                (installed, "--ignored", "--exact", TEST, "--nocapture"), env=env,
            ) as process:
                try:
                    process.wait(timeout=120)
                except subprocess.TimeoutExpired:
                    process.kill()
                    raise
                if process.returncode:
                    raise RuntimeError(f"Installed updater exited with {process.returncode}")
                deadline = time.monotonic() + 30
                while not marker.exists() and time.monotonic() < deadline:
                    time.sleep(0.1)
                if not marker.exists():
                    raise RuntimeError("The new executable did not relaunch")
                if int(marker.read_text()) == process.pid:
                    raise RuntimeError("Clipo did not start a new process")
        finally:
            server.shutdown()
            thread.join()
            os.chdir(pathlib.Path(__file__).resolve().parents[1])

    if marker.with_suffix(".installed").read_text() != version:
        raise RuntimeError("Clipo did not report the candidate as installed")
    verify_version(installed, version, packaged_digest(replacement, candidate))
    print(f"Verified automatic download, installation and restart from {installed_version} to {version}")
    if WINDOWS:
        verify_windows_startup(f'"{installed}"')
        subprocess.run(f'"{install_dir / "Uninstall.exe"}" /S _?={install_dir}', check=True)
        verify_windows_startup(None)
        print("Verified Clipo login startup survives the update and is removed on uninstall")


def main():
    executable = build_test_executable()
    with tempfile.TemporaryDirectory(prefix="clipo-update-ci-", ignore_cleanup_errors=True) as directory:
        root = pathlib.Path(directory)
        if WINDOWS:
            smoke(executable, root, os.environ["PACKAGE_VERSION"])
            return

        # The ephemeral Ubuntu runner lacks a desktop authentication agent. Limit
        # authorization to its test user and the apt-get program used by the updater.
        rules = pathlib.Path("/etc/polkit-1/rules.d/49-clipo-update-ci.rules")
        source = root / rules.name
        source.write_text(
            'polkit.addRule(function(action, subject) {\n'
            '    if (action.id === "org.freedesktop.policykit.exec" &&\n'
            '        action.lookup("program") === "/usr/bin/apt-get" &&\n'
            f'        subject.user === {json.dumps(getpass.getuser())}) {{\n'
            '        return polkit.Result.YES;\n'
            '    }\n'
            '});\n',
            encoding="utf-8",
        )
        run("sudo", "install", "-m", "0644", source, rules)
        try:
            run("sudo", "systemctl", "restart", "polkit")
            smoke(executable, root, os.environ["PACKAGE_VERSION"])
        finally:
            run("sudo", "unlink", rules)


if __name__ == "__main__":
    main()
