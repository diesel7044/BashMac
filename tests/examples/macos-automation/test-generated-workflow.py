"""Test the generated artifact through native Automator and disposable input."""
import pathlib
import shlex
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
PACKAGE = pathlib.Path.home() / "BashMac-Protected"


def run(args, **kwargs):
    return subprocess.run(args, capture_output=True, text=True, timeout=10, **kwargs)


def main():
    with tempfile.TemporaryDirectory(prefix="bashmac-generated-workflow-") as tmp:
        p = pathlib.Path(tmp).resolve()
        marker = p / "must-not-exist"
        tricky = "a 'quoted' argument; " + '$(/usr/bin/touch "' + str(marker) + '")'
        other = "one argument with spaces"
        for mode in ("stdin", "argv"):
            script = p / ("reviewed 'fixture' " + mode + ".sh")
            read_input = (
                'for item in "$@"; do /usr/bin/printf "literal=[%s]\\n" "$item"; done'
                if mode == "argv" else
                'while IFS= read -r item; do /usr/bin/printf "literal=[%s]\\n" "$item"; done'
            )
            script.write_text(
                "#!/bin/sh\nset -eu\n" + read_input + "\n"
                + shlex.quote(str(PACKAGE / "bashmac")) + " pilot policy\n"
                + "uname --kernel-name\n"
            )
            workflow = p / (mode + ".workflow")
            cmd = [sys.executable, HERE / "build-workflow.py", "--script", script, "--workflow", workflow, "--input", mode]
            generated = run(cmd)
            assert generated.returncode == 0, generated.stderr
            raw = (workflow / "Contents/document.wflow").read_bytes()
            duplicate = run(cmd)
            assert duplicate.returncode != 0 and (workflow / "Contents/document.wflow").read_bytes() == raw
            actual = run(
                ["/usr/bin/automator", "-i", "-", workflow],
                input=tricky + "\n" + other + "\n",
            )
            assert actual.returncode == 0, actual.stderr
            # Automator's array printer escapes quotes inside text items.
            output = actual.stdout.replace(r'\"', '"')
            for expected in (f"literal=[{tricky}]", f"literal=[{other}]", "dataless-materialization=off", "Darwin"):
                assert expected in output, (expected, output)
            assert not marker.exists()
            print(f"{mode}: literal lines arrived independently; marker absent; Darwin; policy off; no overwrite")


if __name__ == "__main__":
    main()
