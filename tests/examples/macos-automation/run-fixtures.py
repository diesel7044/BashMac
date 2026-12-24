"""Run only fresh, local Automator and AppleScript fixtures on macOS.

No shortcut import, GUI prompts, provider access, existing workflow inspection,
administrator authorization, or persistent settings.
"""
import pathlib
import plistlib
import shlex
import subprocess
import tempfile

FIXTURE = pathlib.Path(__file__).resolve().with_name("fixture.applescript")
PACKAGE = pathlib.Path.home() / "BashMac-Protected"
POSIX = PACKAGE / "launch" / "bashmac-posix"
ACTOR = "/System/Library/Automator/Run Shell Script.action"


def workflow(destination, command):
    contents = destination / "Contents"
    contents.mkdir(parents=True)
    action = {
        "ActionBundlePath": ACTOR,
        "ActionName": "Run Shell Script",
        "ActionParameters": {
            "COMMAND_STRING": command,
            "CheckedForUserDefaultShell": True,
            "inputMethod": 0,
            "shell": "/bin/sh",
            "source": "",
        },
        "BundleIdentifier": "com.apple.RunShellScript",
        "ignoresInput": False,
        "isViewVisible": True,
    }
    payload = {
        "AMDocumentVersion": "2",
        "actions": [{"action": action, "isViewVisible": True}],
        "connectors": {},
        "workflowMetaData": {
            "workflowTypeIdentifier": "com.apple.Automator.workflow"
        },
    }
    (contents / "document.wflow").write_bytes(plistlib.dumps(payload))


def run(*argv):
    process = subprocess.run(
        argv, capture_output=True, text=True, timeout=10, check=True
    )
    return process.stdout


def main():
    policy = shlex.quote(str(PACKAGE / "bashmac")) + " pilot policy"
    script = (
        '/usr/bin/printf "%s\\n" "$1"; ' + policy
        + '; if uname --kernel-name 2>/dev/null; then '
        + 'echo GNU-FLAG-SUCCEEDED; else echo GNU-FLAG-UNSUPPORTED; fi'
    )
    arg = "fixture with spaces and 'quotes'"
    with tempfile.TemporaryDirectory(prefix="bashmac-automation-") as tmp:
        directory = pathlib.Path(tmp)
        for mode, launcher in (("native", "/bin/sh"), ("protected", str(POSIX))):
            appscript = run("/usr/bin/osascript", str(FIXTURE), launcher, script, arg)
            destination = directory / (mode + ".workflow")
            workflow(destination, "exec " + shlex.join([launcher, "-c", script, "fixture", arg]))
            automator = run("/usr/bin/automator", str(destination))
            expected = "GNU-FLAG-UNSUPPORTED" if mode == "native" else "GNU-FLAG-SUCCEEDED"
            for program, output in (("AppleScript", appscript), ("Automator", automator)):
                assert "fixture with spaces and 'quotes'" in output, output
                assert expected in output, output
                if mode == "protected":
                    assert "dataless-materialization=off" in output, output
                    assert "Darwin" in output, output
                print(f"{program} ({mode}): {output.strip()}")


if __name__ == "__main__":
    main()
