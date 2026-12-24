"""Local routes of BashMac.app: new agents, scripts, options, switch off and on, delete.

Everything runs in a synthetic home under the build folder. The whole check runs inside
a sandbox profile in which macOS refuses to start the real brctl and
fileproviderctl, so a gap in the guard can never lock iCloud. Login Items and the
login session are not touched.
Usage: python3 tests/guard-routes-check.py [BashMac.app]
"""
import os, pathlib, shutil, subprocess, sys, tempfile, time
from labapp import App, DEFAULT, TARGET

PROFILE = ('(version 1)(allow default)(deny process-exec '
           '(literal "/usr/bin/brctl") (literal "/usr/bin/fileproviderctl"))')
results = []


def note(name, ok, detail=""):
    results.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else ": " + str(detail)[:300]))


def main():
    if os.environ.get("BASHMAC_CHECK_SANDBOXED") != "1":
        os.execve("/usr/bin/sandbox-exec", ["sandbox-exec", "-p", PROFILE, sys.executable, *sys.argv],
                  dict(os.environ, BASHMAC_CHECK_SANDBOXED="1"))
    probe = subprocess.run(["/bin/sh", "-c", "/usr/bin/brctl"], capture_output=True, text=True)
    if probe.returncode != 126 or "Usage" in probe.stderr + probe.stdout:
        raise SystemExit("The sandbox does not stop the real brctl; nothing was checked.")
    source = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT

    with tempfile.TemporaryDirectory(prefix="guard-routes.", dir=TARGET) as td:
        d = pathlib.Path(td).resolve()
        home = d / "home"
        home.mkdir(mode=0o700)
        zshenv = home / ".zshenv"
        app = App(source, d / "my apps", home)
        launch = app.launch

        def run(argv, extra=None, cwd=None, limit=20):
            env = {"HOME": str(home), "PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "TMPDIR": str(d)}
            env.update(extra or {})
            try:
                r = subprocess.run(argv, capture_output=True, text=True, env=env, cwd=cwd or d, timeout=limit, stdin=subprocess.DEVNULL)
                return r.returncode, r.stdout, r.stderr
            except subprocess.TimeoutExpired:
                return -1, "", "TIMEOUT"

        def refused(name, argv, extra=None):
            rc, out, err = run(argv, extra)
            note(name, "BashMac:" in err and "ls -lO" in err and (rc == 126 or "rc=126" in out or "xargs" in name), (rc, out, err))

        note("switched on", app.on(), app.log.read_text())
        log = app.log.read_text()
        note("apps get PATH and BASH_ENV", ("setenv PATH %s/icloud:/usr/bin" % app.res) in log and ("setenv BASH_ENV %s/shell.bash" % app.res) in log, log)
        benv = {"BASH_ENV": str(app.res / "shell.bash")}

        # A new agent: an app that starts zsh or bash its own way, no SSH.
        refused("new agent, zsh -c", ["/bin/zsh", "-c", "brctl status"])
        refused("new agent, zsh -lc", ["/bin/zsh", "-lc", "brctl status"])
        refused("new agent, zsh -lc, full path", ["/bin/zsh", "-lc", "/usr/bin/brctl status"])
        refused("new agent, zsh -lc, through xargs", ["/bin/zsh", "-lc", "echo status | xargs brctl"])
        refused("new agent, bash -c", ["/bin/bash", "-c", "brctl status"], benv)
        refused("new agent, bash -lc", ["/bin/bash", "-lc", "brctl status"], benv)
        refused("new agent, bash -c, full path", ["/bin/bash", "-c", "/usr/bin/brctl status"], benv)
        refused("new agent, fileproviderctl dump", ["/bin/zsh", "-c", "fileproviderctl dump"])
        refused("new agent, sh inside zsh -c", ["/bin/zsh", "-c", "/bin/sh -c 'brctl status'"])
        old = {"BASHMAC_PILOT_SHIMS": str(home / "gone/launch"), "BASHMAC_ENV_REEXEC": "1"}
        refused("program started under an older copy, zsh -c", ["/bin/zsh", "-c", "brctl status"], old)
        refused("program started under an older copy, bash -c", ["/bin/bash", "-c", "brctl status"], dict(old, **benv))
        script = d / "s.sh"
        script.write_text("brctl status; echo rc=$?\n/usr/bin/brctl dump; echo rc=$?\n")
        refused("bash script file", ["/bin/bash", str(script)], benv)
        refused("zsh script file", ["/bin/zsh", str(script)])
        live = "'%s/Library/Application Support/CloudDocs/session/db/client.db'" % home
        rc, out, err = run(["/bin/zsh", "-c", "sqlite3 " + live + " 'select 1'"])
        note("sqlite3 on the live iCloud database", rc == 126 and "BashMac:" in err, (rc, err))
        rc, out, err = run(["/bin/zsh", "-c", "sqlite3 :memory: 'select 7'"])
        note("ordinary sqlite3 works", rc == 0 and out == "7\n", (rc, out, err))

        # Ordinary work stays the same.
        rc, out, err = run(["/bin/bash", "-e", "-u", "-o", "pipefail", "-c", "false | true; echo CONTINUED", "n"], benv)
        note("bash -e and pipefail are kept", rc == 1 and "CONTINUED" not in out, (rc, out, err))
        rc, out, err = run(["/bin/zsh", "-e", "-c", "false; echo CONTINUED"])
        note("zsh -e is kept", rc == 1 and "CONTINUED" not in out, (rc, out, err))
        for shell, extra in (("zsh", None), ("bash", benv)):
            rc, out, err = run(["/bin/" + shell, "-c", 'printf "%s|%s|%s\\n" "$0" "$1" "$2"; exit 5', "name", "two words", "$x"], extra)
            note(shell + " -c keeps its arguments and exit code", rc == 5 and out == "name|two words|$x\n", (rc, out, err))
        (d / "tree/a").mkdir(parents=True)
        (d / "tree/a/f.txt").write_text("needle\n")
        rc, out, err = run(["/bin/zsh", "-lc", "find tree -type f -maxdepth 3 && grep -rn needle tree && ls -la tree | wc -l && cat tree/a/f.txt | head -1"])
        note("find, grep, ls, cat and pipes", rc == 0 and out.count("f.txt") == 2 and "needle\n" in out, (rc, out, err))
        rc, out, err = run(["/bin/zsh", "-c", "git init -q g && cd g && git status --short && python3 -c 'print(1)'"])
        note("git and python3", rc == 0 and out == "1\n", (rc, out, err))
        t = []
        for off in ("1", ""):
            start = time.monotonic()
            for _ in range(10):
                run(["/bin/zsh", "-c", "true"], {"BASHMAC_OFF": off})
            t.append((time.monotonic() - start) * 100)
        note("added time per command under 80 ms", t[1] - t[0] < 80, t)
        print("     plain %.0f ms, guarded %.0f ms per command" % tuple(t))

        # A program that was opened under the guard keeps running through the changes.
        (d / "note.txt").write_text("kept\n")
        steps = "read x; cat note.txt; /bin/cat note.txt; uname -s; rm gone.txt; ls gone.txt 2>/dev/null; /bin/bash -c 'echo bash'; "
        def opened():
            (d / "gone.txt").write_text("x")
            p = subprocess.Popen(["/bin/zsh", "-lc", "echo ready; " + steps + "echo end"], cwd=d, text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                 stderr=subprocess.STDOUT, env={"HOME": str(home), "PATH": "/usr/bin:/bin:/usr/sbin:/sbin"})
            p.stdout.readline()
            return p
        want = "kept\nkept\nDarwin\nbash\nend\n"

        def clean(name):
            rc, out, err = run(["/bin/zsh", "-c", 'echo "[$BASHMAC_PILOT_SHIMS]"; whence -p rm; /bin/bash -c "type -p rm"'])
            left = [str(p) for p in (home / "Library").rglob("*BashMac*")] if (home / "Library").exists() else []
            note(name, rc == 0 and out == "[]\n/bin/rm\n/bin/rm\n" and not left and not err, (out, err, left))

        p = opened()
        code = app.off()
        note("switch off: the background part ends", code == 1 and not zshenv.exists(), (code, app.log.read_text()))
        note("switch off: the session variables go", "unsetenv PATH" in app.log.read_text() and "unsetenv BASH_ENV" in app.log.read_text(), app.log.read_text())
        clean("switch off: new shells are the ordinary ones")
        out, _ = p.communicate("go\n", timeout=20)
        note("switch off: an open program works on", out == want, out)
        rc, out, err = run([launch + "/apt", "x"])
        note("switch off: no Linux names are left", rc == 127 and "not found" in err, (rc, err))
        rc, out, err = run([launch + "/bashmac-agent", "/bin/sh", "-c", "type uname; exit 6"])
        note("switch off: launchers run the program itself", rc == 6 and "/usr/bin/uname" in out, (rc, out, err))

        own = b"export MINE=1\n# last line without an end"
        zshenv.write_bytes(own)
        note("on again, next to the person's own .zshenv", app.on() and zshenv.read_bytes().endswith(own), app.log.read_text())
        rc, out, err = run(["/bin/zsh", "-c", 'echo "$MINE"; whence -p uname'])
        note("both work", out == "1\n%s/uname\n" % launch, (out, err))
        p = opened()
        shutil.move(str(app.app), str(d / "deleted.app"))
        end = time.monotonic() + 15
        while app.agent.poll() is None and time.monotonic() < end:
            time.sleep(0.1)
        note("deleted: the background part cleans up and ends", app.agent.poll() == 0 and zshenv.read_bytes() == own, app.log.read_text())
        clean("deleted: new shells are the ordinary ones")
        out, _ = p.communicate("go\n", timeout=20)
        note("deleted: an open program works on", out == want, out)
        # The same with no time to clean up.
        shutil.move(str(d / "deleted.app"), str(app.app))
        app.on()
        app.agent.kill()
        app.agent.wait()
        shutil.move(str(app.app), str(d / "deleted.app"))
        rc, out, err = run(["/bin/zsh", "-ec", 'echo "[$BASHMAC_PILOT_SHIMS]$MINE"'])
        note("deleted with the line still there: shells open", rc == 0 and out == "[]1\n" and not err, (rc, out, err))
        shutil.move(str(d / "deleted.app"), str(app.app))
        app.binary.rename(d / "good")
        shutil.copy(d / "good", app.binary)
        (app.res / "shell.zsh").write_text("if [[ -n x ; then\n")
        note("a damaged copy does not switch on", not app.on() and zshenv.read_bytes() == own and not app.on_file.exists(), app.log.read_text())
        app.off()
    print("%d passed, %d failed" % (sum(results), len(results) - sum(results)))
    return 0 if all(results) else 1


if __name__ == "__main__":
    raise SystemExit(main())
