"""Generate a standalone guarded Automator .workflow without modifying any app."""
import argparse
import pathlib
import plistlib
import shlex
import stat

PACKAGE = pathlib.Path.home() / "BashMac-Protected"
LAUNCHER = PACKAGE / "launch/bashmac-posix"
ACTION = "/System/Library/Automator/Run Shell Script.action"


def path_in_command(path):
    raw = str(path)
    if any(ord(c) < 32 or ord(c) == 127 for c in raw):
        raise ValueError("control characters in executable/script paths are not supported")
    return shlex.quote(raw)


def create(destination, script, input_mode):
    if not script.is_absolute() or destination.suffix != ".workflow":
        raise ValueError("specify an absolute script path and a new .workflow destination")
    # Resolve metadata for one explicitly selected script; never open its body.
    local_script = script.resolve(strict=True)
    library = pathlib.Path.home() / "Library"
    if any(local_script.is_relative_to(library / name) for name in ("Mobile Documents", "CloudStorage")):
        raise ValueError("choose a local reviewed script, not a File Provider path")
    if not stat.S_ISREG(local_script.stat().st_mode):
        raise ValueError("choose a regular, reviewed POSIX script")
    if not LAUNCHER.is_file():
        raise ValueError("install the BashMac user launcher before generating the workflow")

    command = "exec " + path_in_command(LAUNCHER) + " " + path_in_command(local_script) + ' "$@"'
    contents = {
        "AMDocumentVersion": "2",
        "actions": [{"action": {
            "ActionBundlePath": ACTION,
            "ActionName": "Run Shell Script",
            "BundleIdentifier": "com.apple.RunShellScript",
            "ActionParameters": {
                "COMMAND_STRING": command,
                "CheckedForUserDefaultShell": True,
                "shell": "/bin/sh",
                "source": "",
                "inputMethod": 1 if input_mode == "argv" else 0,
            },
        }}],
        "connectors": {},
        "workflowMetaData": {"workflowTypeIdentifier": "com.apple.Automator.workflow"},
    }
    # Refuse existing workflows, even when they are empty or symlinks.
    destination.mkdir(mode=0o700)
    (destination / "Contents").mkdir(mode=0o700)
    with (destination / "Contents/document.wflow").open("xb") as f:
        plistlib.dump(contents, f)


def main():
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--script", required=True, type=pathlib.Path, help="reviewed, absolute local POSIX script path")
    args.add_argument("--workflow", required=True, type=pathlib.Path, help="new .workflow (must not already exist)")
    args.add_argument("--input", required=True, choices=("argv", "stdin"))
    options = args.parse_args()
    try:
        create(options.workflow, options.script, options.input)
    except (OSError, ValueError) as error:
        args.exit(2, f"Workflow not created: {error}\n")


if __name__ == "__main__":
    main()
