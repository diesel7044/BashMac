"""Loopback check of the SSH guard. Never touches the live SSH service.

A private sshd process with its own throwaway keys serves one connection at a
time on 127.0.0.1. HOME points at a synthetic home under the build folder, so the real
~/.zshenv and authorized_keys are neither read nor changed.
A locking iCloud command is tried only after the same route has shown that its
name resolves to the guard. Run unprivileged: python3 tests/ssh-guard-loopback.py [BashMac.app]
"""
import os, pathlib, pwd, shutil, socket, subprocess, sys, tempfile, time
from labapp import App, DEFAULT, TARGET

ENV = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "HOME": os.environ["HOME"], "LC_ALL": "C"}
USER = pwd.getpwuid(os.getuid()).pw_name
results = []


def note(name, ok, detail=""):
    results.append(ok)
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else ": " + detail[:300]))


class Stand:
    def __init__(self, d, home):
        self.d, self.home = d, home
        for key in ("server", "client"):
            if not (d / key).exists():
                subprocess.run(["/usr/bin/ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", str(d / key)], check=True)
        self.control = socket.socket()
        self.control.bind(("127.0.0.1", 0))
        self.control.listen(1)
        self.control.settimeout(10)
        self.port = self.control.getsockname()[1]
        pub = " ".join((d / "server.pub").read_text().split()[:2])
        (d / "known_hosts").write_text("[127.0.0.1]:%d %s\n" % (self.port, pub))
        (d / "sshd.conf").write_text("\n".join([
            "ListenAddress 127.0.0.1", "Port %d" % self.port, "HostKey %s/server" % d,
            "PidFile none", "AllowUsers " + USER, "AuthorizedKeysFile %s/client.pub" % d,
            "PasswordAuthentication no", "KbdInteractiveAuthentication no",
            "AuthenticationMethods publickey", "PermitRootLogin no", "DisableForwarding yes",
            "UsePAM no", "UseDNS no", "StrictModes yes", "LogLevel ERROR",
            "Subsystem sftp /usr/libexec/sftp-server",
            "SetEnv HOME=%s PATH=/usr/bin:/bin:/usr/sbin:/sbin" % home, ""]))
        subprocess.run(["/usr/sbin/sshd", "-t", "-f", str(d / "sshd.conf")], check=True)
        self.opts = ["-F", "/dev/null", "-o", "ConnectTimeout=8", "-o", "BatchMode=yes",
                     "-o", "StrictHostKeyChecking=yes", "-o", "IdentitiesOnly=yes",
                     "-o", "IdentityAgent=none", "-o", "GlobalKnownHostsFile=/dev/null",
                     "-o", "UserKnownHostsFile=%s/known_hosts" % d, "-i", str(d / "client")]

    def client(self, argv, data=None, limit=20):
        c = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=ENV)
        s = None
        try:
            with self.control.accept()[0] as conn:
                s = subprocess.Popen(["/usr/sbin/sshd", "-i", "-e", "-f", str(self.d / "sshd.conf")],
                                     stdin=conn, stdout=conn, stderr=subprocess.PIPE, env=ENV)
                out, err = c.communicate(data, timeout=limit)
            return c.returncode, out, err.decode("utf-8", "replace")
        except (subprocess.TimeoutExpired, socket.timeout):
            return -1, b"", "TIMEOUT"
        finally:
            for p in (c, s):
                if p and p.poll() is None:
                    p.kill()
                    p.wait()

    def ssh(self, command, data=None, tty=False, limit=20):
        argv = ["/usr/bin/ssh", "-tt" if tty else "-T", "-p", str(self.port), *self.opts, USER + "@127.0.0.1"]
        return self.client(argv + ([command] if command else []), data, limit)


def main():
    if os.geteuid() == 0:
        raise SystemExit("Run unprivileged.")
    with tempfile.TemporaryDirectory(prefix="ssh-guard.", dir=TARGET) as td:
        d = pathlib.Path(td).resolve()
        home = d / "home"
        home.mkdir(mode=0o700)
        app = App(pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT, d / "apps", home)
        ok = app.on()
        note("switched on in a synthetic home", ok, app.log.read_text())
        if not ok:
            return 1
        launch = app.launch
        st = Stand(d, home)

        rc, out, err = st.ssh('print -r -- "$BASHMAC_PILOT_SHIMS|$PATH"')
        text = out.decode()
        guarded = rc == 0 and text.startswith(launch + "|") and text.split("|")[1].startswith(launch + ":")
        note("SSH command runs guarded", guarded, "%s %s %s" % (rc, text, err))

        routes = {
            "by name": ("whence -p brctl", "brctl status"),
            "by full path": ("whence -w /usr/bin/brctl", "/usr/bin/brctl status"),
            "inside bash -c": ("/bin/bash -c 'type -p brctl'", "/bin/bash -c 'brctl status'"),
            "inside bash -c by full path": ("/bin/bash -c 'declare -F /usr/bin/brctl && echo function'", "/bin/bash -c '/usr/bin/brctl status'"),
            "inside zsh -lc": ("/bin/zsh -lc 'whence -w brctl'", "/bin/zsh -lc 'brctl status'"),
        }
        for name, (where, command) in routes.items():
            rc, out, err = st.ssh(where)
            found = out.decode().strip()
            if not (found.startswith(launch) or found.endswith("function")):
                note("brctl status refused " + name, False, "resolves to [%s] rc=%s %s, the command was not tried" % (found, rc, err))
                continue
            rc, out, err = st.ssh(command)
            note("brctl status refused " + name, rc == 126 and "BashMac:" in err and "ls -lO" in err, "%s %s" % (rc, err))

        rc, out, err = st.ssh("uname --kernel-name")
        note("Linux spelling is translated", rc == 0 and out == b"Darwin\n", "%s %s" % (rc, err))
        rc, out, err = st.ssh("printf 'a b\\n' | tr a-z A-Z; exit 7")
        note("ordinary command, pipe and exit code", rc == 7 and out == b"A B\n", "%s %s %s" % (rc, out, err))
        blob = os.urandom(3 * 1024 * 1024)
        rc, out, err = st.ssh("cat", blob)
        note("3 MB of binary data through stdin and stdout", rc == 0 and out == blob, "%s %d" % (rc, len(out)))
        rc, out, err = st.ssh("/bin/bash -ec 'false; echo CONTINUED'")
        note("bash -e keeps stopping at an error", rc == 1 and b"CONTINUED" not in out, "%s %s" % (rc, out))
        rc, out, err = st.ssh("/bin/zsh -ec 'false; echo CONTINUED'")
        note("zsh -e keeps stopping at an error", rc == 1 and b"CONTINUED" not in out, "%s %s" % (rc, out))
        rc, out, err = st.ssh(None, b"uname --kernel-name\nexit\n", tty=True)
        note("interactive login", rc == 0 and b"Darwin" in out, "%s %s" % (rc, err))
        flag = d / "background-done"
        rc, out, err = st.ssh("nohup /bin/sh -c 'sleep 2; echo yes > %s' >/dev/null 2>&1 &" % flag)
        time.sleep(4)
        note("background job outlives the connection", rc == 0 and flag.exists(), "%s %s" % (rc, err))

        src = d / "send.bin"
        src.write_bytes(blob)

        def transfers(label):
            for kind, flags in (("sftp transfer", []), ("old scp transfer", ["-O"])):
                back = d / "back.bin"
                far = d / "far.bin"
                for f in (back, far):
                    f.unlink(missing_ok=True) if sys.version_info >= (3, 8) else None
                base = ["/usr/bin/scp", "-q", *flags, "-P", str(st.port), *st.opts]
                a = st.client(base + [str(src), "%s@127.0.0.1:%s" % (USER, far)])
                b = st.client(base + ["%s@127.0.0.1:%s" % (USER, far), str(back)])
                note(label + kind + " both ways", a[0] == 0 and b[0] == 0 and back.exists() and back.read_bytes() == blob, "%s %s" % (a[2], b[2]))

        transfers("")

        # Broken BashMac: SSH has to open as usual every time.
        env_file, zshenv, binary = app.res / "shell.bash", home / ".zshenv", app.binary
        zsh_file = app.res / "shell.zsh"
        good_bin, good_env, good_zsh = binary.read_bytes(), env_file.read_bytes(), zsh_file.read_bytes()

        def opens(label, limit=15):
            rc, out, err = st.ssh("echo OPEN; exit 3", limit=limit)
            rt, ot, et = st.ssh(None, b"echo OPEN-$((40+2))\nexit\n", tty=True, limit=limit)
            note("SSH opens when " + label, rc == 3 and b"OPEN" in out and rt == 0 and b"OPEN-42" in ot, "command %s %s, login %s %s" % (rc, err, rt, et))

        def put(path, data):
            path.unlink()
            path.write_bytes(data)
            path.chmod(0o755)

        put(binary, b"this is not a program\n")
        opens("the BashMac program is damaged")
        put(binary, b"#!/bin/sh\nexit 1\n")
        opens("BashMac fails at once")
        put(binary, b"#!/bin/sh\nexec /bin/sleep 60\n")
        opens("BashMac hangs")
        put(binary, good_bin)
        put(env_file, b"function broken { if ; then\n")
        opens("shell.bash has a syntax error")
        put(env_file, good_env)
        put(zsh_file, b"if [[ -n x ; then\n")
        opens("shell.zsh has a syntax error")
        put(zsh_file, good_zsh)
        rc, out, err = st.ssh('print -r -- "$BASHMAC_PILOT_SHIMS"')
        note("guard is back after the repair", out.decode().strip() == launch, "%s %s" % (rc, err))
        app.agent.kill()
        app.agent.wait()
        app.app.rename(home / "moved")
        opens("BashMac is missing and its line is still in .zshenv")
        transfers("without BashMac: ")
        (home / "moved").rename(app.app)
        app.on()
        app.off()
        opens("BashMac is switched off")
        note("nothing is left in .zshenv", not zshenv.exists())
    print("%d passed, %d failed" % (sum(results), len(results) - sum(results)))
    return 0 if all(results) else 1


if __name__ == "__main__":
    raise SystemExit(main())
