#!/usr/bin/env python3
"""Exercise Mano's release planner, package checks and publisher without GitHub credentials."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import yaml


WORKFLOW = Path(__file__).resolve().parents[1] / "workflows/mano-release.yml"
# Keep 'on' and boolean inputs as their original strings.
RELEASE = yaml.load(WORKFLOW.read_text(encoding="utf-8"), Loader=yaml.BaseLoader)
JOBS = RELEASE["jobs"]
WINDOWS = yaml.load(WORKFLOW.with_name("windows.yml").read_text(encoding="utf-8"),
                    Loader=yaml.BaseLoader)
PLAN = next(s["run"] for s in JOBS["plan"]["steps"] if s.get("id") == "targets")
COLLECT = next(s["run"] for s in JOBS["publish"]["steps"] if "LINUX_TARGETS" in s.get("env", {}))
PUBLISH = next(s["run"] for s in JOBS["publish"]["steps"] if "BUILD_SHA" in s.get("env", {}))
LINUX = ["ubuntu-24.04", "ubuntu-latest", "debian-latest"]


def run_step(script, directory, **inputs):
    return subprocess.run(["bash", "-eo", "pipefail"], input=script, cwd=directory,
                          env={"PATH": os.environ["PATH"], **inputs}, text=True,
                          capture_output=True, timeout=10)


class ReleaseTests(unittest.TestCase):
    def plan(self, target="All", tag="", event="workflow_dispatch", valid=True):
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp, "outputs")
            result = run_step(PLAN, tmp, GITHUB_OUTPUT=output, GITHUB_EVENT_NAME=event,
                              TARGET=target, TAG=tag)
            if not valid:
                self.assertNotEqual(result.returncode, 0)
                return
            self.assertEqual(result.returncode, 0, result.stderr)
            return dict(line.split("=", 1) for line in output.read_text().splitlines())

    def test_selected_branches_cannot_access_shared_caches(self):
        for workflow in (RELEASE, WINDOWS):
            for name, job in workflow["jobs"].items():
                with self.subTest(job=name):
                    self.assertEqual(job.get("cache-mode", workflow.get("cache-mode")), "none")

    def test_manual_publishing_and_downloads(self):
        triggers = RELEASE["on"]
        self.assertNotIn("push", triggers)
        inputs = triggers["workflow_dispatch"]["inputs"]
        self.assertEqual(inputs["architecture"]["default"], "All")
        self.assertEqual(inputs["release_tag"]["default"], "")
        self.assertIn("github.event_name == 'workflow_dispatch'", JOBS["publish"]["if"])
        self.assertIn("inputs.release_tag != ''", JOBS["publish"]["if"])
        for job in (JOBS["linux"], JOBS["termux"], WINDOWS["jobs"]["package"]):
            steps = job["steps"]
            upload = next(s for s in steps if s.get("id") == "upload")
            self.assertEqual(upload["with"]["retention-days"], "3")
            self.assertTrue(any("steps.upload.outputs.artifact-url" in str(s) for s in steps))

    def test_targets(self):
        targets = {
            "All": (LINUX, "true", "true"),
            "Ubuntu 24.04 LTS (x86_64)": ([LINUX[0]], "false", "false"),
            "Ubuntu latest (x86_64)": ([LINUX[1]], "false", "false"),
            "Debian latest (x86_64)": ([LINUX[2]], "false", "false"),
            "Termux (aarch64)": ([], "true", "false"),
            "Windows 10/11 (x86_64)": ([], "false", "true"),
        }
        options = RELEASE["on"]["workflow_dispatch"]["inputs"]["architecture"]["options"]
        self.assertCountEqual(options, targets)
        for target, expected in targets.items():
            for tag in ("", "release/9.4"):
                with self.subTest(target=target, tag=tag):
                    outputs = self.plan(target=target, tag=tag)
                    self.assertEqual((json.loads(outputs["linux"]), outputs["termux"],
                                      outputs["windows"]), expected)

    def test_windows_release_and_ci_use_the_same_build(self):
        ci = yaml.load(WORKFLOW.with_name("test-builder.yml").read_text(encoding="utf-8"),
                       Loader=yaml.BaseLoader)
        for workflow in (RELEASE, ci):
            self.assertEqual(workflow["jobs"]["windows"]["uses"], "./.github/workflows/windows.yml")
        self.assertEqual(JOBS["plan"]["outputs"]["windows"], "${{ steps.targets.outputs.windows }}")
        self.assertEqual(JOBS["windows"]["if"], "needs.plan.outputs.windows == 'true'")
        self.assertIn("windows", JOBS["publish"]["needs"])
        self.assertIn("needs.windows.result == 'success'", JOBS["publish"]["if"])
        steps = WINDOWS["jobs"]["package"]["steps"]
        upload = next(s for s in steps if s.get("id") == "upload")
        self.assertEqual(upload["with"]["name"], "mano-windows-x86_64")
        self.assertTrue(any("test-windows.py" in s.get("run", "") for s in steps[:steps.index(upload)]))

    def test_all_builds_use_the_dispatch_commit(self):
        # GitHub's branch picker already selects the workflow and its source.
        self.assertNotIn("branch", RELEASE["on"]["workflow_dispatch"]["inputs"])
        for name in ("plan", "linux", "regression", "termux", "source"):
            with self.subTest(job=name):
                job = WINDOWS["jobs"][name] if name == "source" else JOBS[name]
                refs = [s["with"]["ref"] for s in job["steps"]
                        if s.get("uses", "").startswith("actions/checkout@")]
                self.assertEqual(refs, ["${{ github.sha }}"])
        publish = next(s for s in JOBS["publish"]["steps"] if "BUILD_SHA" in s.get("env", {}))
        self.assertEqual(publish["env"]["BUILD_SHA"], "${{ github.sha }}")

    def test_pr_targets_and_invalid_input(self):
        pr = self.plan(event="pull_request", target="")
        self.assertEqual(json.loads(pr["linux"]), LINUX[:2])
        self.assertEqual(pr["termux"], "false")
        self.assertEqual(pr["windows"], "false")
        self.plan(target="unknown", valid=False)
        for tag in ("--help", "bad tag", "refs/tags/v9.4", "v*"):
            with self.subTest(tag=tag):
                self.plan(tag=tag, valid=False)

    def test_package_integrity(self):
        packages = {
            "mano-ubuntu-24.04-x86_64": ["mano-ubuntu-24.04-x86_64.tar.gz"],
            "mano-ubuntu-latest-x86_64": ["mano-9.4-mano.tar.gz", "mano-ubuntu-latest-x86_64.tar.gz"],
            "mano-debian-latest-x86_64": ["mano-debian-latest-x86_64.tar.gz"],
            "mano-termux-aarch64": ["mano_9.4_aarch64.deb"],
            "mano-windows-x86_64": ["mano-windows-x86_64.zip"],
        }
        for target in ("Termux (aarch64)", "Windows 10/11 (x86_64)", "All"):
            plan = self.plan(target)
            for corrupt in (False, True):
                with self.subTest(target=target, corrupt=corrupt), tempfile.TemporaryDirectory() as tmp:
                    expected = set()
                    for artifact, files in packages.items():
                        if target != "All" and target.split()[0].lower() not in artifact:
                            continue
                        folder = Path(tmp, "artifacts", artifact)
                        folder.mkdir(parents=True)
                        sums = []
                        for name in files:
                            package = folder / name
                            package.write_bytes(name.encode())
                            digest = hashlib.sha256(package.read_bytes()).hexdigest()
                            marker = "*" if name.endswith(".zip") else " "
                            sums.append(f"{digest} {marker}{name}\n")
                            expected.add(name)
                        (folder / "SHA256SUMS").write_text("".join(sums))
                        expected.add("SHA256SUMS-" + artifact)
                    if corrupt:
                        package.write_bytes(b"damaged")
                    result = run_step(COLLECT, tmp, GITHUB_WORKSPACE=tmp, LINUX_TARGETS=plan["linux"],
                                      TERMUX=plan["termux"], WINDOWS=plan["windows"])
                    self.assertEqual(result.returncode == 0, not corrupt, result.stderr)
                    if corrupt:
                        self.assertFalse(Path(tmp, "release", package.name).exists())
                    else:
                        self.assertEqual(set(os.listdir(Path(tmp, "release"))), expected)


class PublishTests(unittest.TestCase):
    """Use a real local Git remote and simulate only the GitHub release service."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.repo = self.root / "origin.git"
        self.repo.mkdir()
        self.git("init", "-q")
        self.git("config", "user.name", "Release Test")
        self.git("config", "user.email", "test@example.invalid")
        self.git("commit", "-q", "--allow-empty", "-m", "built")
        self.sha = self.git("rev-parse", "HEAD")
        self.git("commit", "-q", "--allow-empty", "-m", "other")
        self.tag = "release/9.4"
        self.release = self.root / "metadata"
        self.calls = self.root / "calls"
        self.calls.touch()
        assets = self.root / "release"
        assets.mkdir()
        self.package = assets / "mano.tar.gz"
        self.package.write_bytes(b"package")
        self.digest = hashlib.sha256(self.package.read_bytes()).hexdigest()
        (assets / "SHA256SUMS-mano").write_text(f"{self.digest}  mano.tar.gz\n")

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.repo, text=True).strip()

    def publish(self, *, interrupt="", success=True):
        # Record every write, including any files passed directly to create.
        service = r"""
        gh() {
          if [[ "$1 $2" == 'release view' ]]; then
            if [[ "$INTERRUPT" == view ]]; then echo 'HTTP 403' >&2; return 1; fi
            if [[ ! -f metadata ]]; then echo 'release not found' >&2; return 1; fi
            cat metadata
            return
          fi
          echo "$*" >> calls
          case "$1 $2" in
            'api '*)
              [[ "$*" == *"--method POST"* && "$*" == *"repos/$GH_REPO/git/refs"* &&
                 "$*" == *"ref=refs/tags/$TAG"* &&
                 "$*" == *"sha=$BUILD_SHA"* ]] || return 1
              if [[ "$INTERRUPT" == tag ]]; then git -C origin.git tag "$TAG" HEAD; fi
              git -C origin.git tag "$TAG" "$BUILD_SHA" ;;
            'release create')
              if [[ "$INTERRUPT" == create ]]; then git -C origin.git tag -f "$TAG" HEAD; fi
              while [[ $# -gt 0 && "$1" != --notes ]]; do shift; done
              jq -n --arg body "${2:-}" '{assets: [], isDraft: true, body: $body}' > metadata ;;
            'release upload')
              if [[ "$INTERRUPT" == upload ]]; then git -C origin.git tag -f "$TAG" HEAD; fi
              if [[ "$INTERRUPT" == partial ]]; then return 1; fi ;;
            'release edit') ;;
            *) return 1 ;;
          esac
        }
        """
        result = run_step(service + PUBLISH, self.root, GH_REPO="origin", TAG=self.tag,
                          GITHUB_SERVER_URL=str(self.root), BUILD_SHA=self.sha,
                          GITHUB_RUN_ID="101", INTERRUPT=interrupt)
        self.assertEqual(result.returncode == 0, success, result.stdout + result.stderr)
        return self.calls.read_text().splitlines()

    def test_new_release_stages_assets_before_publishing(self):
        calls = self.publish()
        self.assertEqual(self.git("rev-parse", self.tag), self.sha)
        create, upload, edit = [c for c in calls if c.startswith("release ")]
        self.assertIn("--draft", create)
        self.assertFalse(any(arg.startswith("release/") and arg != self.tag for arg in create.split()))
        self.assertEqual(upload, f"release upload {self.tag} release/SHA256SUMS-mano release/mano.tar.gz")
        self.assertIn("--draft=false", edit)

    def test_lookup_error_does_not_create_a_release(self):
        self.assertEqual(self.publish(interrupt="view", success=False), [])

    def test_concurrent_push_cannot_be_overwritten(self):
        calls = self.publish(interrupt="tag", success=False)
        self.assertEqual(self.git("rev-parse", self.tag), self.git("rev-parse", "HEAD"))
        self.assertFalse(any(c.startswith("release ") for c in calls))

    def test_changed_tag_during_creation_stops_before_upload(self):
        calls = self.publish(interrupt="create", success=False)
        self.assertTrue(any(c.startswith("release create ") for c in calls))
        self.assertFalse(any("release/mano.tar.gz" in c or "release edit " in c for c in calls))

    def test_changed_tag_during_upload_keeps_draft(self):
        calls = self.publish(interrupt="upload", success=False)
        self.assertTrue(any(c.startswith("release upload ") for c in calls))
        self.assertFalse(any(c.startswith("release edit ") for c in calls))

    def test_interrupted_draft_can_resume_on_the_same_run(self):
        calls = self.publish(interrupt="partial", success=False)
        self.assertFalse(any(c.startswith("release edit ") for c in calls))
        draft = json.loads(self.release.read_text())
        draft["assets"] = [{"name": self.package.name, "state": "uploaded", "digest": f"sha256:{self.digest}"}]
        self.release.write_text(json.dumps(draft))
        self.calls.write_text("")
        upload, edit = self.publish()
        self.assertEqual(upload, f"release upload {self.tag} release/SHA256SUMS-mano")
        self.assertEqual(edit, f"release edit {self.tag} --draft=false")

    def test_wrong_tag_stops_before_writes(self):
        self.git("tag", self.tag, "HEAD")
        self.assertEqual(self.publish(success=False), [])

    def test_retry_skips_matching_assets_and_accepts_annotated_tags(self):
        self.git("tag", "-a", self.tag, self.sha, "-m", "release")
        assets = [{"name": self.package.name, "state": "uploaded", "digest": f"sha256:{self.digest}"}]
        self.release.write_text(json.dumps({"assets": assets, "isDraft": False}))
        self.assertEqual(self.publish(), [f"release upload {self.tag} release/SHA256SUMS-mano"])
        self.calls.write_text("")
        sums = self.package.with_name("SHA256SUMS-mano")
        digest = hashlib.sha256(sums.read_bytes()).hexdigest()
        assets.append({"name": sums.name, "state": "uploaded", "digest": f"sha256:{digest}"})
        self.release.write_text(json.dumps({"assets": assets, "isDraft": False}))
        self.assertEqual(self.publish(), [])

    def test_unverified_asset_blocks_all_uploads(self):
        self.git("tag", self.tag, self.sha)
        for state, digest in (("uploaded", "sha256:" + "0" * 64), ("uploaded", None),
                              ("starter", f"sha256:{self.digest}")):
            with self.subTest(state=state, digest=digest):
                asset = {"name": self.package.name, "state": state, "digest": digest}
                self.release.write_text(json.dumps({"assets": [asset], "isDraft": False}))
                self.assertEqual(self.publish(success=False), [])

    def test_unrelated_draft_is_untouched(self):
        self.git("tag", self.tag, self.sha)
        self.release.write_text(json.dumps({"assets": [], "isDraft": True, "body": "Work in progress"}))
        self.assertEqual(self.publish(success=False), [])


if __name__ == "__main__":
    unittest.main(verbosity=2)
