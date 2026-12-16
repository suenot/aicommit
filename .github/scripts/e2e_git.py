#!/usr/bin/env python3
"""End-to-end check of the git calls aicommit makes, on a throwaway repository.

The built binary talks to a local mock of an OpenAI-compatible API, so no
network access or real provider is needed. On Windows the directories that
hold sh.exe are removed from PATH first: aicommit must run git directly, not
through a POSIX shell (issue #92).

Usage: python .github/scripts/e2e_git.py target/debug/aicommit
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

MESSAGE = "feat: add files with unusual names"
# The --by-feature grouping request: the first two files form one commit.
GROUP_PROMPT = "Group these staged changes into commits"
GROUPS = "1 2\n3"
PROMPTS = []
# Characters a shell would treat as syntax. A double quote is left out:
# Windows does not allow it in file names.
NAMES = ["two  spaces.txt", "x$(touch PWNED).txt", "semi;colon & amp.txt", "it's.txt", "файл.txt"]
WINDOWS = os.name == "nt"


class MockApi(BaseHTTPRequestHandler):
    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"{}")
        prompt = "".join(m.get("content", "") for m in request.get("messages", []))
        PROMPTS.append(prompt)
        content = GROUPS if GROUP_PROMPT in prompt else MESSAGE
        body = json.dumps({"choices": [{"message": {"role": "assistant", "content": content}}]}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


def path_without_shell():
    """PATH with every directory that holds sh.exe removed, git still reachable."""
    git = shutil.which("git")
    parts = [p for p in os.environ["PATH"].split(os.pathsep) if p and not (Path(p) / "sh.exe").exists()]
    if not shutil.which("git", path=os.pathsep.join(parts)):
        # Git for Windows keeps a git.exe without the POSIX tools in Git\cmd.
        parts.append(str(Path(git).resolve().parent.parent / "cmd"))
    path = os.pathsep.join(parts)
    if not shutil.which("git", path=path):
        sys.exit("cannot keep git on PATH without sh.exe")
    # Only sh matters: the old code ran "sh -c". System32 holds bash.exe, the WSL
    # launcher, which stays on PATH and is not a POSIX shell for Windows paths.
    left = shutil.which("sh", path=path)
    if left:
        sys.exit(f"sh is still on PATH: {left}")
    return path


def main():
    binary = Path(sys.argv[1]).resolve()
    if WINDOWS and binary.suffix != ".exe":
        binary = binary.with_suffix(".exe")

    server = HTTPServer(("127.0.0.1", 0), MockApi)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    config = {
        "providers": [{"OpenAICompatible": {
            "id": "e2e", "provider": "openai_compatible", "api_key": "e2e",
            "api_url": "http://127.0.0.1:%d/v1/chat/completions" % server.server_port,
            "model": "e2e", "max_tokens": 200, "temperature": 0.2,
        }}],
        "active_provider": "e2e",
    }

    tmp = Path(tempfile.mkdtemp(prefix="aicommit-e2e-"))
    env = dict(os.environ, GIT_TERMINAL_PROMPT="0")
    if WINDOWS:
        # aicommit finds its config through the Windows profile folder, which
        # environment variables do not change, so only a CI runner may be used.
        if os.environ.get("CI") != "true":
            sys.exit("on Windows this check runs only in CI: it writes ~/.aicommit.json")
        config_path = Path(os.environ["USERPROFILE"]) / ".aicommit.json"
        if config_path.exists():
            sys.exit("%s already exists" % config_path)
        env["PATH"] = path_without_shell()
    else:
        env["HOME"] = str(tmp / "home")
        config_path = tmp / "home" / ".aicommit.json"
        config_path.parent.mkdir()
    config_path.write_text(json.dumps(config), encoding="utf-8")

    def git(*args, cwd):
        return subprocess.run(["git", *args], cwd=cwd, env=env, check=True,
                              capture_output=True, encoding="utf-8").stdout.strip()

    def aicommit(*args, cwd):
        run = subprocess.run([str(binary), "--no-gitignore-check", *args], cwd=cwd, env=env,
                             capture_output=True, encoding="utf-8", errors="replace")
        if run.returncode != 0:
            sys.exit("aicommit %s failed (exit %d):\n%s%s" % (" ".join(args), run.returncode, run.stdout, run.stderr))
        return run.stdout

    def check(ok, what):
        print(("ok    " if ok else "FAIL  ") + what)
        if not ok:
            sys.exit(1)

    try:
        origin, repo, other = tmp / "origin.git", tmp / "repo", tmp / "other"
        git("init", "-q", "--bare", "-b", "main", str(origin), cwd=tmp)
        git("init", "-q", "-b", "main", str(repo), cwd=tmp)
        for key, value in [("user.name", "e2e"), ("user.email", "e2e@example.com"), ("commit.gpgsign", "false")]:
            git("config", key, value, cwd=repo)
        git("remote", "add", "origin", str(origin), cwd=repo)
        (repo / "README.md").write_text("e2e\n", encoding="utf-8")
        git("add", "README.md", cwd=repo)
        git("commit", "-q", "-m", "chore: init", cwd=repo)

        # --add --push: stage everything, commit, set the upstream and push.
        for name in NAMES:
            (repo / name).write_text(name + "\n", encoding="utf-8")
        aicommit("--add", "--push", cwd=repo)
        check(git("log", "-1", "--format=%s", cwd=repo) == MESSAGE, "commit made with the generated message")
        tracked = set(git("ls-files", "-z", cwd=repo).split("\0"))
        check(all(name in tracked for name in NAMES), "file names with spaces, quotes and shell syntax committed as is")
        check(not (repo / "PWNED").exists() and "PWNED" not in tracked, "no shell ran a file name")
        check(git("rev-parse", "@{upstream}", cwd=repo) == git("rev-parse", "HEAD", cwd=repo), "upstream set and pushed")

        # --pull: a commit from another clone is merged before the push.
        git("clone", "-q", str(origin), str(other), cwd=tmp)
        for key, value in [("user.name", "e2e"), ("user.email", "e2e@example.com"), ("commit.gpgsign", "false")]:
            git("config", key, value, cwd=other)
        (other / "from-other.txt").write_text("other\n", encoding="utf-8")
        git("add", "from-other.txt", cwd=other)
        git("commit", "-q", "-m", "chore: from other", cwd=other)
        git("push", "-q", "origin", "main", cwd=other)
        (repo / "local.txt").write_text("local\n", encoding="utf-8")
        aicommit("--add", "--pull", "--push", cwd=repo)
        check((repo / "from-other.txt").exists(), "remote commit pulled")
        check(git("rev-parse", "origin/main", cwd=repo) == git("rev-parse", "HEAD", cwd=repo), "merge pushed")

        # --pull --push on a branch that is not on origin yet: no pull, still a push.
        git("switch", "-q", "-c", "new-branch", cwd=repo)
        (repo / "branch.txt").write_text("branch\n", encoding="utf-8")
        aicommit("--add", "--pull", "--push", cwd=repo)
        check(git("ls-remote", "origin", "refs/heads/new-branch", cwd=repo).startswith(git("rev-parse", "HEAD", cwd=repo)),
              "--pull --push pushes a new branch")
        git("switch", "-q", "main", cwd=repo)
        git("merge", "-q", "--ff-only", "new-branch", cwd=repo)

        # --amend: the last commit is replaced, not added to.
        count = git("rev-list", "--count", "HEAD", cwd=repo)
        (repo / "local.txt").write_text("local, amended\n", encoding="utf-8")
        aicommit("--add", "--amend", cwd=repo)
        check(git("rev-list", "--count", "HEAD", cwd=repo) == count, "amend keeps the commit count")
        check(git("status", "--porcelain", cwd=repo) == "", "amend committed the change")

        # --add stages deletions and the whole repository, also from a subdirectory.
        (repo / NAMES[0]).unlink()
        (repo / "sub").mkdir()
        (repo / "sub" / "new.txt").write_text("new\n", encoding="utf-8")
        aicommit("--add", cwd=repo / "sub")
        check(NAMES[0] not in git("ls-files", "-z", cwd=repo).split("\0"), "--add commits a deleted file")
        check(git("status", "--porcelain", cwd=repo) == "", "--add from a subdirectory stages the whole repository")

        # --by-file: a commit per file, a rename is one commit, unstaged edits stay.
        count = int(git("rev-list", "--count", "HEAD", cwd=repo))
        (repo / "added.txt").write_text("added\n", encoding="utf-8")
        (repo / NAMES[3]).write_text("staged\n", encoding="utf-8")
        git("add", "added.txt", NAMES[3], cwd=repo)
        (repo / NAMES[3]).write_text("staged\nunstaged\n", encoding="utf-8")
        git("mv", NAMES[4], "renamed.txt", cwd=repo)
        git("rm", "-q", NAMES[2], cwd=repo)
        aicommit("--by-file", cwd=repo / "sub")
        check(int(git("rev-list", "--count", "HEAD", cwd=repo)) == count + 4, "--by-file makes one commit per file")
        changes = [git("diff-tree", "-r", "-M", "--no-commit-id", "--name-status", f"HEAD~{k}", cwd=repo).splitlines()
                   for k in range(4)]
        check(all(len(c) == 1 for c in changes)
              and sorted(c[0].split("\t")[0] for c in changes) == ["A", "D", "M", "R100"],
              "--by-file commits each file, and a rename, on its own")
        check(git("show", f"HEAD:{NAMES[3]}", cwd=repo) == "staged", "--by-file commits the staged content")
        check(git("diff", "--name-only", cwd=repo) == NAMES[3] and git("diff", "--cached", "--name-only", cwd=repo) == "",
              "--by-file leaves unstaged edits in the working tree")
        git("commit", "-qam", "unstaged edit", cwd=repo)

        # --by-feature: the model groups the files, one commit per group.
        count = int(git("rev-list", "--count", "HEAD", cwd=repo))
        for name in ["feat_a.txt", "feat_b.txt", "other.txt"]:
            (repo / name).write_text(name + "\n", encoding="utf-8")
        del PROMPTS[:]
        aicommit("--add", "--by-feature", cwd=repo)
        grouping = [p for p in PROMPTS if GROUP_PROMPT in p]
        check(len(grouping) == 1 and "[1] feat_a.txt" in grouping[0] and "[3] other.txt" in grouping[0],
              "--by-feature sends the numbered files once")
        files = [git("diff-tree", "-r", "--no-commit-id", "--name-only", f"HEAD~{k}", cwd=repo).splitlines()
                 for k in (1, 0)]
        check(int(git("rev-list", "--count", "HEAD", cwd=repo)) == count + 2
              and files == [["feat_a.txt", "feat_b.txt"], ["other.txt"]],
              "--by-feature makes one commit per group")

        # stdout holds only the message: scripts and the prepare-commit-msg hook read it.
        (repo / "local.txt").write_text("local, hook\n", encoding="utf-8")
        check(aicommit("--dry-run", cwd=repo).splitlines() == [MESSAGE], "--dry-run prints only the message")
        check(aicommit("--last", cwd=repo).splitlines() == [MESSAGE], "--last prints only the message")
        aicommit("--hook=install", cwd=repo)
        git("add", "local.txt", cwd=repo)
        hook_env = dict(env, GIT_EDITOR="true", PATH=str(binary.parent) + os.pathsep + env["PATH"])
        subprocess.run(["git", "commit", "-q"], cwd=repo, env=hook_env, check=True, capture_output=True)
        check(git("log", "-1", "--format=%B", cwd=repo) == MESSAGE, "the hook writes only the message")
        # --version-*: bump the version file, copy it into each manifest and
        # commit only those files.
        ver = tmp / "ver"
        git("init", "-q", "-b", "main", str(ver), cwd=tmp)
        for key, value in [("user.name", "e2e"), ("user.email", "e2e@example.com"), ("commit.gpgsign", "false")]:
            git("config", key, value, cwd=ver)
        manifests = {
            "Cargo.toml": '[package]\nname = "demo"\nversion = "0.0.0"\n\n[dependencies]\nserde = { version = "1" }\n',
            "package.json": '{\n  "name": "demo",\n  "version": "0.0.0",\n  "engines": {"node": ">=18"}\n}\n',
            "pyproject.toml": '[project]\nname = "demo"\nversion = "0.0.0"\n',
            "gradle.properties": "group=demo\nversion=0.0.0\n",
            "pom.xml": "<project>\n  <parent><version>9</version></parent>\n  <version>0.0.0</version>\n</project>\n",
            "Chart.yaml": 'apiVersion: v2\nname: demo\nversion: 0.0.0\nappVersion: "0.0.0"\n',
        }
        for name, text in [*manifests.items(), ("version", "1.4.9\n"), ("notes.txt", "draft\n")]:
            (ver / name).write_text(text, encoding="utf-8")
        git("add", ".", cwd=ver)
        git("commit", "-q", "-m", "init", cwd=ver)
        (ver / "notes.txt").write_text("unrelated edit\n", encoding="utf-8")
        aicommit("--version-file", "version", "--version-iterate", "--version-cargo", "--version-npm",
                 "--version-python", "--version-gradle", "--version-maven", "--version-helm", cwd=ver)
        committed = sorted(git("diff-tree", "-r", "--no-commit-id", "--name-only", "HEAD", cwd=ver).splitlines())
        check(committed == sorted([*manifests, "version"]), "--version-* commits only the version files")
        check((ver / "version").read_text(encoding="utf-8") == "1.4.10\n"
              and all((ver / name).read_text(encoding="utf-8") == text.replace("0.0.0", "1.4.10")
                      for name, text in manifests.items()),
              "--version-* writes the new version and keeps the rest of each file")
        check(git("diff", "--name-only", cwd=ver) == "notes.txt", "--version-* leaves other edits unstaged")
        # commitlint: the project's rules go into the prompt and
        # header-max-length caps the subject line.
        (ver / ".commitlintrc.yml").write_text(
            "rules:\n  type-enum: [2, always, [feat, deps]]\n  header-max-length: [2, always, 20]\n", encoding="utf-8")
        git("add", ".", cwd=ver)
        check(aicommit("--dry-run", cwd=ver).splitlines() == ["feat: add files with"],
              "commitlint header-max-length caps the subject line")
        check("commitlint (.commitlintrc.yml)" in PROMPTS[-1] and "one of feat, deps." in PROMPTS[-1],
              "the commitlint rules are in the prompt")
    finally:
        server.shutdown()
        config_path.unlink(missing_ok=True)
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
