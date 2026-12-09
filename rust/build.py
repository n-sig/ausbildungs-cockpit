"""Baut das Cockpit: Rust -> WebAssembly -> dropzone.html im Hauptordner.

Aufruf (aus dem Ordner rust/):
    python build.py            # baut und schreibt in den Hauptordner
    python build.py --out DIR  # schreibt stattdessen nach DIR (z. B. fuer die Demo-Seite)

Braucht: Rust mit Ziel wasm32-unknown-unknown und wasm-bindgen-cli 0.2.130
    rustup target add wasm32-unknown-unknown
    cargo install wasm-bindgen-cli --version 0.2.130

Das JavaScript-Bindeglied von wasm-bindgen wird direkt in dropzone.html
eingebettet (per Hash in der Content-Security-Policy erlaubt). So braucht
der lokale Server keinen passenden MIME-Typ fuer .js-Dateien, und die
.wasm-Datei wird als Bytes geladen - das klappt mit jedem Server.
"""
import argparse
import base64
import os
import hashlib
import pathlib
import re
import shutil
import subprocess
import sys
import tomllib

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent


def run(cmd, env=None):
    print("+", " ".join(str(c) for c in cmd))
    subprocess.run(cmd, check=True, cwd=HERE, env=env)


def cargo_env():
    """Lokale Pfade (mit Benutzernamen) nicht in die .wasm-Datei schreiben."""
    env = os.environ.copy()
    home = pathlib.Path.home()
    cargo_home = pathlib.Path(os.environ.get("CARGO_HOME", home / ".cargo")).resolve()
    maps = [f"--remap-path-prefix={cargo_home}=/cargo", f"--remap-path-prefix={HERE}=/cockpit", f"--remap-path-prefix={home}=/home"]
    old = env.get("CARGO_ENCODED_RUSTFLAGS", "")
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(([old] if old else []) + maps)
    env.pop("RUSTFLAGS", None)
    return env


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=str(ROOT))
    ap.add_argument("--skip-cargo", action="store_true")
    args = ap.parse_args()
    out = pathlib.Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)

    version = tomllib.loads((HERE / "Cargo.toml").read_text("utf-8"))["package"]["version"]
    if not args.skip_cargo:
        run(["cargo", "build", "--release", "--target", "wasm32-unknown-unknown"], env=cargo_env())
    pkg = HERE / "target" / "pkg"
    if pkg.exists():
        shutil.rmtree(pkg)
    run(["wasm-bindgen", "--target", "web", "--no-typescript", "--remove-name-section", "--remove-producers-section", "--out-dir", str(pkg), "--out-name", "cockpit",
         str(HERE / "target" / "wasm32-unknown-unknown" / "release" / "cockpit.wasm")])

    glue = (pkg / "cockpit.js").read_text("utf-8")
    glue = re.sub(r"^export \{[^}]*\};?\s*$", "", glue, flags=re.M)
    glue = re.sub(r"^export (class|function|const|let|async function) ", r"\1 ", glue, flags=re.M)
    if re.search(r"^export ", glue, flags=re.M) or "import " in glue.split("\n", 1)[0]:
        sys.exit("Unerwartetes Format von cockpit.js (export/import) - build.py anpassen.")
    loader = (HERE / "assets" / "loader.js").read_text("utf-8").replace("__VERSION__", version)
    script = "\n" + glue.rstrip() + "\n\n" + loader.rstrip() + "\n"
    digest = base64.b64encode(hashlib.sha256(script.encode("utf-8")).digest()).decode()

    html = (HERE / "assets" / "index.html").read_text("utf-8")
    style = (HERE / "assets" / "style.css").read_text("utf-8").rstrip()
    html = html.replace("__VERSION__", version).replace("__SCRIPT_HASH__", "sha256-" + digest)
    html = html.replace("__STYLE__", style)
    html = html.replace("\n__SCRIPT__\n", script)
    for marker in ("__VERSION__", "__SCRIPT_HASH__", "__STYLE__", "__SCRIPT__"):
        if marker in html:
            sys.exit(f"Platzhalter {marker} nicht ersetzt")

    def write(name, text):
        (out / name).write_text(text.replace("\r\n", "\n"), "utf-8", newline="\n")
        print("  ->", out / name)

    write("dropzone.html", html)
    write("python-runner.html", (HERE / "assets" / "python-runner.html").read_text("utf-8"))
    write("sw.js", (HERE / "assets" / "sw.js").read_text("utf-8"))
    wasm = (pkg / "cockpit_bg.wasm").read_bytes()
    # Sicherheitsnetz: die Datei wird oeffentlich verteilt
    if pathlib.Path.home().name.encode() in wasm or str(HERE).encode() in wasm:
        sys.exit("Abbruch: In cockpit_bg.wasm steht noch ein lokaler Pfad mit Benutzernamen. Ohne --skip-cargo neu bauen.")
    shutil.copyfile(pkg / "cockpit_bg.wasm", out / "cockpit_bg.wasm")
    print("  ->", out / "cockpit_bg.wasm", f"({(out / 'cockpit_bg.wasm').stat().st_size // 1024} KB)")
    print(f"Fertig: Cockpit {version}")


if __name__ == "__main__":
    main()
