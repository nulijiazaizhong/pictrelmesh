import json
import os
import re
import subprocess
from pathlib import Path


SUBJECT = re.compile(r"\[release\]bump ([0-9]+\.[0-9]+\.[0-9]+)")
PROJECTS = {
    "windows": ("client/pubspec.yaml", r"^version: (\S+)$", "v"),
    "android": ("client/Android/app/build.gradle.kts", r'^\s*versionName = "([^"]+)"$', "android-v"),
    "server": ("server/Cargo.toml", r'^version = "([^"]+)"$', "server-v"),
}


def version_at(project, sha):
    path, pattern, _ = PROJECTS[project]
    source = subprocess.run(["git", "show", f"{sha}:{path}"], capture_output=True, encoding="utf-8")
    if source.returncode:
        return None
    match = re.search(pattern, source.stdout, re.MULTILINE)
    return match[1] if match else None


def select(commits):
    releases = {project: [] for project in PROJECTS}
    tags = set()
    for commit in commits:
        match = SUBJECT.fullmatch(commit["message"].partition("\n")[0])
        if not match:
            continue
        sha, version = commit["id"], match[1]
        matches = [p for p in PROJECTS if version_at(p, sha) == version]
        if len(matches) > 1:
            matches = [p for p in matches if version_at(p, f"{sha}^1") != version]
        if not matches:
            raise SystemExit(f"{sha}: no unique or newly bumped project for {version}")
        for project in matches:
            tag = PROJECTS[project][2] + version
            if tag in tags:
                raise SystemExit(f"Duplicate release in this push: {tag}")
            tags.add(tag)
            existing = subprocess.check_output(
                ["git", "tag", "--list", tag, "--format=%(objectname)"], text=True
            ).strip()
            if existing and existing != sha:
                raise SystemExit(f"{tag} already points to another commit")
            releases[project].append({"sha": sha, "version": version})
    return releases


if __name__ == "__main__":
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        for project, targets in select(event["commits"]).items():
            print(f"{project}={json.dumps(targets)}", file=output)
