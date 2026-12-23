import os
import re
import subprocess
import tomllib


VERSION = r"[0-9]+\.[0-9]+\.[0-9]+"
CACHE_INPUTS = (
    "Cargo.toml",
    "Cargo.lock",
    ".github/workflows/package.yml",
    ".github/scripts/plan-package.py",
    "packaging/linux/install-build-deps.sh",
)


def command_output(*args):
    return subprocess.check_output(args, text=True).strip()


def version_number(tag):
    if re.fullmatch(f"v{VERSION}", tag):
        return tuple(map(int, tag[1:].split(".")))
    return ()


def next_release_tag(repository):
    releases = command_output(
        "gh", "api", "--paginate", f"repos/{repository}/releases?per_page=100",
        "--jq", ".[] | [.tag_name, .draft, .prerelease] | @tsv",
    )
    released_tags = set()
    latest_published = ()
    for line in releases.splitlines():
        tag, draft, prerelease = line.split("\t")
        released_tags.add(tag)
        if draft == prerelease == "false":
            latest_published = max(latest_published, version_number(tag))

    tags = command_output("git", "tag", "--list", "v*").splitlines()
    pending = [
        tag for tag in tags
        if version_number(tag) > latest_published and tag not in released_tags
    ]
    return min(pending, key=version_number, default="")


def cache_inputs_changed(repository, branch, commit):
    warm_runs = command_output(
        "gh", "api", "--method", "GET",
        f"repos/{repository}/actions/workflows/package.yml/runs",
        "-f", f"branch={branch}", "-f", "event=schedule", "-f", "status=success",
        "--jq", '.workflow_runs[] | select(.display_title == "Warm Clipo build caches") | .head_sha',
    )
    if not warm_runs:
        return True

    previous_commit = warm_runs.splitlines()[0]
    if subprocess.run(
        ("git", "cat-file", "-e", f"{previous_commit}^{{commit}}"),
        stderr=subprocess.DEVNULL,
    ).returncode:
        return True

    diff = subprocess.run(
        ("git", "diff", "--quiet", previous_commit, commit, "--", *CACHE_INPUTS)
    )
    if diff.returncode > 1:
        diff.check_returncode()
    return diff.returncode == 1


def main():
    repository = os.environ["GITHUB_REPOSITORY"]
    commit = os.environ["GITHUB_SHA"]
    ref_name = os.environ["GITHUB_REF_NAME"]
    checked_tag = ref_name if os.environ["GITHUB_REF_TYPE"] == "tag" else ""
    schedule = os.environ.get("SCHEDULE", "")
    release_tag = ""
    mode = "package"

    if schedule == "17 13 * * *":
        release_tag = next_release_tag(repository)
        if not release_tag:
            print("No new stable tag is waiting to be released.")
            return
        commit = command_output("git", "rev-parse", f"refs/tags/{release_tag}^{{commit}}")
        checked_tag = release_tag
        mode = "release"
    elif schedule or (not checked_tag and os.environ.get("WARM_CACHE_ONLY") == "true"):
        if schedule and not cache_inputs_changed(repository, ref_name, commit):
            print("Build dependencies are unchanged since the last successful warm-up.")
            return
        mode = "warm"

    manifest = command_output("git", "show", f"{commit}:Cargo.toml")
    version = tomllib.loads(manifest)["package"]["version"]
    if not re.fullmatch(VERSION, version):
        raise SystemExit("Packaging expects a numeric major.minor.patch version")
    if checked_tag and checked_tag != f"v{version}":
        raise SystemExit(f"Release tag must match Cargo.toml: v{version}")

    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        print(f"commit={commit}", f"mode={mode}", f"release_tag={release_tag}",
              f"version={version}", sep="\n", file=output)


if __name__ == "__main__":
    main()
