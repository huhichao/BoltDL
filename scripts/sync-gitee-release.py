#!/usr/bin/env python3
"""Sync a tagged release and its binary assets to Gitee Releases via Gitee API v5.

Environment variables:
  GITEE_TOKEN               Required Gitee Personal Access Token (scope: projects / repo).
  GITEE_OWNER               Gitee owner/namespace (default: chaocloud).
  GITEE_REPO                Gitee repository name (default: BoltDL).
  GITHUB_REPO               Source GitHub owner/repo for link rewriting (default: huhichao/BoltDL).
  TAG                       Release tag name, e.g. v0.3.0 (required).
  ASSETS_DIR                Directory containing release asset files to upload (required).
  NOTES_FILE                Optional path to Markdown release notes file.
  TARGET_COMMITISH          Branch or commit SHA for the Gitee release (default: main).
  PUSH_GIT_TAG              Set to "0" to skip pushing the tag to Gitee (default: "1").
  ALLOW_SKIP_IF_NO_TOKEN    Set to "1" to exit 0 with a notice if GITEE_TOKEN is empty.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request


API_BASE = "https://gitee.com/api/v5"


def redact(text: str, secret: str) -> str:
    if not secret:
        return text
    return text.replace(secret, "***")


def api_request(
    method: str,
    path: str,
    token: str,
    payload: dict | None = None,
    query: dict | None = None,
) -> tuple[int, dict | list | str]:
    params = dict(query or {})
    if method in ("GET", "DELETE"):
        params["access_token"] = token
    url = f"{API_BASE}{path}"
    if params:
        url += "?" + urllib.parse.urlencode(params)

    data = None
    headers = {"User-Agent": "BoltDL-Release-Sync/1.0"}
    if payload is not None:
        body = dict(payload)
        body["access_token"] = token
        data = json.dumps(body).encode("utf-8")
        headers["Content-Type"] = "application/json;charset=UTF-8"

    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=60) as resp:
            raw = resp.read().decode("utf-8", errors="replace")
            try:
                return resp.status, json.loads(raw) if raw.strip() else {}
            except json.JSONDecodeError:
                return resp.status, raw
    except urllib.error.HTTPError as e:
        raw = e.read().decode("utf-8", errors="replace")
        try:
            parsed = json.loads(raw) if raw.strip() else raw
        except json.JSONDecodeError:
            parsed = raw
        return e.code, parsed


def push_git_refs(owner: str, repo: str, token: str, tag: str) -> None:
    remote_url = f"https://{urllib.parse.quote(owner, safe='')}:{urllib.parse.quote(token, safe='')}@gitee.com/{owner}/{repo}.git"

    # Best-effort sync of main branch so Gitee mirror stays up to date with the release commit.
    main_check = subprocess.run(
        ["git", "rev-parse", "--verify", "refs/remotes/origin/main"],
        capture_output=True,
        text=True,
    )
    if main_check.returncode == 0:
        res_main = subprocess.run(
            ["git", "push", remote_url, "refs/remotes/origin/main:refs/heads/main"],
            capture_output=True,
            text=True,
        )
        if res_main.returncode == 0:
            print(f"Synced main branch to Gitee ({owner}/{repo}).")
        else:
            print(
                f"Note: skipping main branch push ({redact(res_main.stderr.strip(), token)})."
            )

    # Ensure the tag itself exists on Gitee before creating the Release.
    res_tag = subprocess.run(
        ["git", "push", remote_url, f"refs/tags/{tag}:refs/tags/{tag}"],
        capture_output=True,
        text=True,
    )
    if res_tag.returncode != 0:
        err = redact(res_tag.stderr.strip() or res_tag.stdout.strip(), token)
        raise RuntimeError(f"Failed to push tag {tag} to Gitee: {err}")
    print(f"Pushed tag {tag} to Gitee ({owner}/{repo}).")


def build_gitee_notes(notes_file: str, github_repo: str, gitee_owner: str, gitee_repo: str, tag: str) -> str:
    if notes_file and os.path.isfile(notes_file):
        text = open(notes_file, encoding="utf-8").read().strip()
        gh_prefix = f"https://github.com/{github_repo}/releases/download/{tag}/"
        gitee_prefix = f"https://gitee.com/{gitee_owner}/{gitee_repo}/releases/download/{tag}/"
        text = text.replace(gh_prefix, gitee_prefix)
        return text
    return f"BoltDL {tag}"


def upload_asset(owner: str, repo: str, release_id: int, token: str, filepath: str) -> None:
    filename = os.path.basename(filepath)
    url = f"{API_BASE}/repos/{owner}/{repo}/releases/{release_id}/attach_files"
    last_err = ""
    for attempt in range(1, 4):
        proc = subprocess.run(
            [
                "curl",
                "-sS",
                "--connect-timeout",
                "30",
                "--max-time",
                "300",
                "-w",
                "\n%{http_code}",
                "-X",
                "POST",
                "-F",
                f"access_token={token}",
                "-F",
                f"file=@{filepath};filename={filename}",
                url,
            ],
            capture_output=True,
            text=True,
        )
        out_lines = proc.stdout.rsplit("\n", 1)
        body = out_lines[0] if len(out_lines) == 2 else proc.stdout
        status = int(out_lines[1]) if len(out_lines) == 2 and out_lines[1].isdigit() else 0
        if proc.returncode == 0 and 200 <= status < 300:
            print(f"  Uploaded {filename} ({os.path.getsize(filepath)} bytes)")
            return
        last_err = f"HTTP {status}: {redact(body.strip() or proc.stderr.strip(), token)}"
        print(f"  Upload attempt {attempt}/3 failed for {filename}: {last_err}")
        if attempt < 3:
            time.sleep(attempt * 3)
    raise RuntimeError(f"Failed to upload {filename} to Gitee: {last_err}")


def main() -> int:
    token = os.environ.get("GITEE_TOKEN", "").strip()
    allow_skip = os.environ.get("ALLOW_SKIP_IF_NO_TOKEN", "0") == "1"
    if not token:
        msg = (
            "GITEE_TOKEN secret is not configured; skipping Gitee Release sync. "
            "Add a Gitee Personal Access Token (projects scope) as repository secret GITEE_TOKEN "
            "and run the 'Sync Release to Gitee' workflow to publish."
        )
        if allow_skip:
            print(f"::notice::{msg}")
            return 0
        print(f"::error::{msg}", file=sys.stderr)
        return 1

    owner = os.environ.get("GITEE_OWNER", "chaocloud").strip()
    repo = os.environ.get("GITEE_REPO", "BoltDL").strip()
    github_repo = os.environ.get("GITHUB_REPO", "huhichao/BoltDL").strip()
    tag = os.environ.get("TAG", "").strip()
    assets_dir = os.environ.get("ASSETS_DIR", "").strip()
    notes_file = os.environ.get("NOTES_FILE", "").strip()
    target_commitish = os.environ.get("TARGET_COMMITISH", "main").strip() or "main"
    push_tag = os.environ.get("PUSH_GIT_TAG", "1") != "0"

    if not tag:
        print("::error::TAG environment variable is required.", file=sys.stderr)
        return 1
    if not assets_dir or not os.path.isdir(assets_dir):
        print(f"::error::ASSETS_DIR does not exist: {assets_dir}", file=sys.stderr)
        return 1

    if push_tag:
        push_git_refs(owner, repo, token, tag)

    notes = build_gitee_notes(notes_file, github_repo, owner, repo, tag)
    title = f"BoltDL {tag}"
    prerelease = "-" in tag

    # 1. Check whether the release already exists on Gitee
    status, data = api_request("GET", f"/repos/{owner}/{repo}/releases/tags/{urllib.parse.quote(tag, safe='')}", token)
    release_payload = {
        "tag_name": tag,
        "name": title,
        "body": notes,
        "target_commitish": target_commitish,
        "prerelease": prerelease,
    }

    if status == 200 and isinstance(data, dict) and "id" in data:
        release_id = int(data["id"])
        print(f"Updating existing Gitee release #{release_id} for {tag}...")
        up_status, up_data = api_request("PATCH", f"/repos/{owner}/{repo}/releases/{release_id}", token, payload=release_payload)
        if not (200 <= up_status < 300):
            raise RuntimeError(f"Failed to update Gitee release: HTTP {up_status} {redact(str(up_data), token)}")
    elif status == 404 or (status == 200 and (data is None or data == {} or data == "")):
        print(f"Creating Gitee release for {tag}...")
        cr_status, cr_data = api_request("POST", f"/repos/{owner}/{repo}/releases", token, payload=release_payload)
        if not (200 <= cr_status < 300) or not isinstance(cr_data, dict) or "id" not in cr_data:
            raise RuntimeError(f"Failed to create Gitee release: HTTP {cr_status} {redact(str(cr_data), token)}")
        release_id = int(cr_data["id"])
        print(f"Created Gitee release #{release_id} for {tag}.")
    else:
        raise RuntimeError(f"Unexpected response querying Gitee release {tag}: HTTP {status} {redact(str(data), token)}")

    # 2. List existing attachments so re-runs replace same-named files cleanly
    existing_by_name: dict[str, list[int]] = {}
    af_status, af_data = api_request("GET", f"/repos/{owner}/{repo}/releases/{release_id}/attach_files", token)
    if af_status == 200 and isinstance(af_data, list):
        for item in af_data:
            if isinstance(item, dict) and "name" in item and "id" in item:
                existing_by_name.setdefault(str(item["name"]), []).append(int(item["id"]))

    # 3. Upload all assets from assets_dir
    files = sorted(
        f for f in os.listdir(assets_dir)
        if os.path.isfile(os.path.join(assets_dir, f))
    )
    print(f"Uploading {len(files)} release assets to Gitee release #{release_id}...")
    for filename in files:
        for old_id in existing_by_name.get(filename, []):
            del_status, _ = api_request(
                "DELETE",
                f"/repos/{owner}/{repo}/releases/{release_id}/attach_files/{old_id}",
                token,
            )
            if 200 <= del_status < 300:
                print(f"  Removed old attachment {filename} (#{old_id})")
        upload_asset(owner, repo, release_id, token, os.path.join(assets_dir, filename))

    print(f"Gitee release published: https://gitee.com/{owner}/{repo}/releases/tag/{tag}")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        print(f"::error::{exc}", file=sys.stderr)
        sys.exit(1)
