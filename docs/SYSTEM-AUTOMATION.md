# macOS automation: opt-in per action

The permanent user package supplies `~/BashMac-Protected/launch/bashmac-posix`.
It routes a normal `/bin/sh` process through BashMac without globally replacing
a shell. Inside that process, the supported command forms use the compatible
macOS commands and the macOS no-materialization policy is inherited by child
processes. It is not a full static preflight of arbitrary shell scripts. An
existing workflow keeps its original behavior until changed. Independent
Shortcuts actions, application scripting commands, and services launched
outside this process are not covered.

## Automator: Run Shell Script

In a **duplicate** workflow, keep the action shell as `/bin/sh`. For a reviewed
POSIX script already saved to a local path, the action body can be exactly:

```sh
exec "$HOME/BashMac-Protected/launch/bashmac-posix" "/absolute/local/path/job.sh" "$@"
```

Keep the existing **Pass input** selection: when passed as arguments, `"$@"`
keeps separate elements (including spaces and shell characters); with input
passed to stdin, the `exec` preserves the incoming stream. Do not switch a
zsh- or Bash-specific script to sh silently: keep its original interpreter by
using `bashmac-agent /absolute/native/interpreter SCRIPT "$@"` instead. Revert
by using the original saved workflow. See [Apple's Automator action guide](https://support.apple.com/guide/automator/autbbd4cc11c/mac).

## AppleScript: do shell script

Keep the script path fixed, pass data as quoted arguments, and never assemble
a script by injecting input text. For example:

```applescript
set launcherPath to (POSIX path of (path to home folder)) & "BashMac-Protected/launch/bashmac-posix"
set fixedScriptPath to "/absolute/local/path/job.sh"
set payloadText to "one argument with spaces"
do shell script ((quoted form of launcherPath) & " " & (quoted form of fixedScriptPath) & " " & (quoted form of payloadText))
```

Do not use `with administrator privileges` for this setup. Rollback is the
original AppleScript command in the original script or an unchanged copy.

## Shortcuts: Run Shell Script

Use the same POSIX adapter above in a **separate test shortcut** only if the
Run Shell Script action is already available under the user's policy. Use a
fixed local script and pass input as arguments or stdin rather than inserting
variables into shell source. Run a shortcut that you created or approved with
`/usr/bin/shortcuts run "<test shortcut name>"`; the native CLI takes an
existing name or identifier, not an arbitrary shell argv. If script actions
are disabled or require approval, leave privacy settings as they are.
No existing shortcut was listed, imported, edited or executed. The Shortcuts
action integration is **documented but not end-to-end tested here**. See
[Apple's Shortcuts privacy settings](https://support.apple.com/guide/shortcuts-mac/advanced-shortcuts-settings-apdfeb05586f/mac).

## Verification

`/usr/bin/python3 tests/examples/macos-automation/run-fixtures.py` runs only disposable
local workflows against the permanent package. It calls the native
`/usr/bin/automator` command with a generated `.workflow` invoking the genuine
Apple Run Shell Script action, and `/usr/bin/osascript` with a genuine AppleScript
`do shell script` call. Both baseline and guarded versions preserved a
positional argument with spaces and quotes. Both guarded versions translated
the GNU-only `uname --kernel-name` form to the native result `Darwin`, and
reported `dataless-materialization=off`; both raw versions rejected that GNU
flag. AppleScript's raw route reported `not-off`. The raw Automator workflow
already reported `off` in this measured runtime: do not credit BashMac for
introducing that flag to the stock Automator action or assume every existing
workflow has the same setting. No real placeholder was opened, no user
workflows changed, and no automation permission prompt or settings change
was needed.

## Reusable developer workflow without importing a Shortcut

The installed `shortcuts help run` describes a name or identifier, not a
standalone Shortcut file. The other CLI functions list, view, or sign
Shortcuts; there is no documented isolated file runner. [Apple's command-line
guide](https://support.apple.com/en-gb/guide/shortcuts-mac/apd455c82f02/mac) also
explains that signing sends a copy to Apple for validation. This pilot does
not sign, import or inspect private shortcuts. A runnable distributable
`.shortcut` file was not generated or tested. The optional Shortcuts action
recipe above remains for a user-created test shortcut with the existing
permissions unchanged.

Instead, generate a self-contained Automator workflow document that points to
one explicitly selected, reviewed **local POSIX script** and the existing
BashMac user package. It is tied to those absolute paths on the target Mac and does
not bundle or install a script. No Automator UI or Shortcuts registration is
needed to run the generated document:

```sh
/usr/bin/python3 tests/examples/macos-automation/build-workflow.py \
  --script /absolute/local/path/job.sh \
  --workflow /absolute/local/path/GuardedJob.workflow \
  --input argv
/usr/bin/printf '%s\n' 'one argument with spaces' 'another argument' \
  | /usr/bin/automator -i - /absolute/local/path/GuardedJob.workflow
```

With `--input argv`, Automator passes each text input item as a separate
argument. With `--input stdin`, the action passes the text items to the script
as lines on stdin. Neither mode supports arbitrary binary data or embedded
newlines inside a single CLI input item. Generated actions keep the script
path fixed and forward input through `"$@"` or stdin, never into shell
source. The generator refuses to overwrite an existing document.

Run the artifact test with
`/usr/bin/python3 tests/examples/macos-automation/test-generated-workflow.py`.
In testing, both generated modes ran through the genuine Apple Run Shell
Script action. Each preserved literal spaces, quotes and shell syntax in
the test text, did not create a marker that would have indicated execution
of the text, reported `dataless-materialization=off`, translated the
GNU-only uname flag, and refused generation over an existing workflow.
No existing workflows, personal Shortcuts, cloud files or settings were
used in this test.
