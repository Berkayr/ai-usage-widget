# Queue v1

## Workflow

Enable Claude or Codex tracking first and keep the existing snapshot collector
running. From the project directory, add a command with
`quotacore queue add --provider codex --when reset -- codex exec "Review the tests"`.
DEB and RPM packages install the `quotacore` command; from a source checkout,
use `python3 -m quotacore` instead.
Codex and `reset` are the defaults. Quote a percentage rule such as
`--when 'percent<80'` to protect the angle bracket from the calling shell.

Use `queue list` for job IDs, commands, states, results and the next estimated
eligibility time, and `queue remove ID` to delete an entry. In the desktop app,
**Settings → Queue** shows job IDs, providers, counts, results and estimates.
Use `queue run-due` for a single pass, or opt into the Linux timer below.

## Quota and execution

The runner reads the local `snapshot.json` from the existing quotacore collector.
It makes no provider queries. It uses the selected provider's primary session
and weekly windows, accepting observations up to ten minutes old. Missing,
unknown, stale or estimated usage holds the job. A percentage rule requires all
reported primary windows to be strictly below the threshold. Any reported
reset time must still be in the future.

A reset rule records the latest reset among full primary windows, or the next
primary reset when none is full. When no suitable observation exists at add
time, the worker records the target when it sees one. A fresh observation at
or after that target must confirm usable quota before dispatch. Estimates depend
on collector and worker cadence and can change with usage.

Eligible entries execute in insertion order during each pass. The worker saves
the running state before launch and records the exit code after completion.
A launch error or an interrupted job is visible in the result. Interrupted
entries require manual inspection before submitting another job.

## Trust and platform

Queue files are plaintext under `$XDG_STATE_HOME/quotacore/queue/`
(default `~/.local/state/quotacore/queue/`, with `QUOTACORE_HOME` honored).
A private directory (0700) and files (0600), ownership checks and symlink
rejection protect the queue from other unprivileged users. Processes running
under the same UID share that trust boundary. Keep the state path under a
directory you control using a path without symlinks. Add only commands you
intend to run unattended. The worker passes the stored argument vector directly
to the executable in the original project directory, with the worker's
environment and closed stdin. Before launching a job, the worker checks that the
recorded path is a directory owned by the current user, with group and other
write permissions disabled and no symbolic link at the final path component.
Use noninteractive foreground commands and an absolute executable path when the
systemd user manager's PATH differs. A job that leaves a background process
running keeps the worker lock open, and later runs start nothing until that
process exits. Queued commands use their own network and
credential settings. Arguments can contain sensitive data. Settings displays
job metadata and exit codes. Jobs write to the `queue run-due` process's stdout
and stderr. The supplied systemd service discards both streams.

Linux ships an opt-in systemd user timer under
[`packaging/systemd/user/`](../../packaging/systemd/user/). Install quotacore for
the Python interpreter in the service, or set its `WorkingDirectory` to an
absolute source checkout path. For packaged deb/rpm installs, change
`ExecStart` in the copied service to `/usr/bin/quotacore queue run-due`. Copy both
units to `~/.config/systemd/user/`, run `systemctl --user daemon-reload`, then enable with
`systemctl --user enable --now quotacore-queue.timer`. To stop future passes,
run `systemctl --user disable --now quotacore-queue.timer`. The timer uses the
same state path as the CLI when both environments share the same overrides.

Windows scheduling and ACLs, prompt or session management, automatic retries,
cloud sync, and queue editing in Settings are outside v1.
