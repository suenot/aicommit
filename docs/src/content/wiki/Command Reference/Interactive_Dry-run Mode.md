# Interactive and Dry-run Modes

aicommit can show a message before it commits, in two ways:

- `--generate` (`-g`) is interactive: you pick a message, edit it, or ask for a new one, and aicommit commits the one you accept.
- `--dry-run` prints one message and changes nothing.

## --generate: pick, edit or regenerate

```bash
aicommit -g          # one message, then a menu
aicommit -g 3        # three different messages to pick from
aicommit --add -g 2  # stage everything first
```

`N` is 1 to 5 (1 when you leave it out). For `N` above 1, aicommit sends one request per message, and each request lists the earlier subjects so the model writes a different one. So `-g 3` costs three requests.

With several messages you first pick one; the menu also has **Regenerate**, **Add context and regenerate** and **Cancel**. Then the chosen message is shown with this menu:

| Choice | What it does |
| --- | --- |
| Commit | Commits this message (and runs `--pull`, `--push` and the version flags as usual). |
| Edit in $EDITOR | Opens the message in `$VISUAL` or `$EDITOR` (vi or Notepad if neither is set). Everything from the `>8` line down is ignored. Close without saving to keep the message as it was. |
| Regenerate | Asks for new messages that differ from the ones shown. |
| Add context and regenerate | Asks what changed and why, adds your answer to the prompt for this run, and asks again. Context adds up over several rounds. |
| Cancel | Commits nothing. Esc and q do the same. |

All message options work here too: `aicommit -g 2 --gitmoji --locale ru`.

`--generate` needs a terminal. In scripts, CI or git hooks use `--dry-run` or `--github-action`. It cannot be used together with `--dry-run`, `--watch` or `--github-action`.

If you cancel after `--version-iterate`, `--version-cargo` or `--version-npm`, the version files are already updated and staged; aicommit says so.

## --dry-run: print a message

```bash
aicommit --dry-run
```

Prints the message to stdout and exits. Log lines, retry notes, warnings and errors go to stderr, so `msg=$(aicommit --dry-run)` captures only the message. `--verbose` is the exception: its debug output goes to stdout. It uses the staged changes, or the unstaged ones when nothing is staged.

## --clipboard: copy instead of committing

```bash
aicommit --clipboard        # or -c
aicommit -g 3 -c            # pick one of three, then copy it
```

Copies the message and commits nothing, for example to paste it into an IDE's commit box. Like `--dry-run`, it uses the staged changes, or the unstaged ones when nothing is staged (untracked files are not part of a diff; stage them with `--add`). With `--dry-run` the message is printed and copied.

The copy is made by the system tool: `pbcopy` on macOS, PowerShell's `Set-Clipboard` on Windows, and `wl-copy`, `xclip` or `xsel` on Linux (`wl-copy` first under Wayland). On Linux install one of them if aicommit says none was found. `--clipboard` cannot be used with `--push`, `--push-all`, `--pull`, the version flags, `--watch` or `--github-action`.

## --amend: a new message for the last commit

```bash
aicommit --amend            # rewrite the last commit's message
git add fix.rs && aicommit --amend -g   # add a file to the last commit and pick a message
```

aicommit describes what the amended commit will hold: the last commit plus anything staged now (the index against the last commit's parent), then runs `git commit --amend`. It works on the first commit of a repository too.

If the last commit is already on a remote, aicommit says so: after amending, pushing needs `--force-with-lease`. aicommit never force-pushes, so `--amend` cannot be used with `--push`, `--push-all` or `--pull`, nor with the version flags, `--watch` or `--github-action`. With `--dry-run` or `--clipboard` it only shows or copies the new message.

## --last: the last generated message

```bash
aicommit --last             # print it
aicommit --last -c          # copy it
```

Every generated message is saved in the repository's git directory (`.git/AICOMMIT_LAST_MSG`). When a commit fails, for example because a pre-commit hook rejects it, aicommit prints the message and how to retry; after fixing the problem, `aicommit --last | git commit -F -` commits it without a new request. After a failed `--amend`, check that `HEAD` is still the commit to amend and run `aicommit --last | git commit --amend -F -`.

The file holds the latest message generated in the repository, so a later run (an IDE preview, another terminal) replaces it; the failure output keeps your message either way. An `--amend` is refused when the last commit or the staged changes change while the message is being written, and in a shallow clone whose last commit has a parent that was not fetched.
