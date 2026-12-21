#!/usr/bin/env python3
"""Exercise Mano's release planner and package checks without GitHub credentials."""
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
PLAN = next(s["run"] for s in JOBS["plan"]["steps"] if s.get("id") == "targets")
COLLECT = next(s["run"] for s in JOBS["publish"]["steps"] if "LINUX_TARGETS" in s.get("env", {}))
LINUX = ["ubuntu-24.04", "ubuntu-latest", "debian-latest"]
SHA = "a" * 40


def run_step(script, directory, **inputs):
    return subprocess.run(["bash", "-eo", "pipefail"], input=script, cwd=directory,
                          env={"PATH": os.environ["PATH"], **inputs}, text=True,
                          capture_output=True, timeout=10)


class ReleaseTests(unittest.TestCase):
    def plan(self, target="All", branch="master", tag="", event="workflow_dispatch", valid=True):
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp, "outputs")
            result = run_step(PLAN, tmp, GITHUB_OUTPUT=output, GITHUB_EVENT_NAME=event,
                              GITHUB_SHA=SHA, GITHUB_REF="refs/heads/master",
                              TARGET=target, BRANCH=branch, TAG=tag)
            if not valid:
                self.assertNotEqual(result.returncode, 0)
                return
            self.assertEqual(result.returncode, 0, result.stderr)
            return dict(line.split("=", 1) for line in output.read_text().splitlines())

    def test_selected_branches_cannot_access_shared_caches(self):
        for name, job in JOBS.items():
            with self.subTest(job=name):
                mode = job.get("cache-mode", RELEASE.get("cache-mode"))
                self.assertEqual(mode, "none")

    def test_manual_publishing_and_downloads(self):
        triggers = RELEASE["on"]
        self.assertNotIn("push", triggers)
        inputs = triggers["workflow_dispatch"]["inputs"]
        self.assertEqual(inputs["architecture"]["default"], "All")
        self.assertEqual(inputs["branch"]["default"], "Repository default")
        self.assertIn("github.event.repository.default_branch", JOBS["plan"]["env"]["BRANCH"])
        self.assertEqual(inputs["release_tag"]["default"], "")
        self.assertIn("github.event_name == 'workflow_dispatch'", JOBS["publish"]["if"])
        self.assertIn("inputs.release_tag != ''", JOBS["publish"]["if"])
        for name in ("linux", "termux"):
            steps = JOBS[name]["steps"]
            upload = next(s for s in steps if s.get("id") == "upload")
            self.assertEqual(upload["with"]["retention-days"], "3")
            self.assertTrue(any("steps.upload.outputs.artifact-url" in str(s) for s in steps))

    def test_targets(self):
        targets = {
            "All": (LINUX, "true"),
            "Ubuntu 24.04 LTS (x86_64)": ([LINUX[0]], "false"),
            "Ubuntu latest (x86_64)": ([LINUX[1]], "false"),
            "Debian latest (x86_64)": ([LINUX[2]], "false"),
            "Termux (aarch64)": ([], "true"),
        }
        options = RELEASE["on"]["workflow_dispatch"]["inputs"]["architecture"]["options"]
        self.assertCountEqual(options, targets)
        for target, expected in targets.items():
            for tag in ("", "release/9.4"):
                with self.subTest(target=target, tag=tag):
                    outputs = self.plan(target=target, tag=tag)
                    self.assertEqual((json.loads(outputs["linux"]), outputs["termux"]), expected)

    def test_ref_selection_and_invalid_input(self):
        self.assertEqual(self.plan()["ref"], SHA)
        self.assertEqual(self.plan(branch="updatec")["ref"], "refs/heads/updatec")
        pr = self.plan(event="pull_request", target="", branch="")
        self.assertEqual(pr["ref"], SHA)
        self.assertEqual(json.loads(pr["linux"]), LINUX[:2])
        self.assertEqual(pr["termux"], "false")
        self.plan(branch="bad..branch", valid=False)
        self.plan(target="unknown", valid=False)
        for tag in ("--help", "bad tag", "refs/tags/v9.4", "v*"):
            with self.subTest(tag=tag):
                self.plan(tag=tag, valid=False)

    def test_package_integrity(self):
        for corrupt in (False, True):
            with self.subTest(corrupt=corrupt), tempfile.TemporaryDirectory() as tmp:
                folder = Path(tmp, "artifacts", "mano-termux-aarch64")
                folder.mkdir(parents=True)
                package = folder / "mano_9.4_aarch64.deb"
                package.write_bytes(b"package")
                digest = hashlib.sha256(package.read_bytes()).hexdigest()
                (folder / "SHA256SUMS").write_text(f"{digest}  {package.name}\n")
                if corrupt:
                    package.write_bytes(b"damaged")
                result = run_step(COLLECT, tmp, GITHUB_WORKSPACE=tmp, LINUX_TARGETS="[]", TERMUX="true")
                self.assertEqual(result.returncode == 0, not corrupt, result.stderr)
                self.assertEqual(Path(tmp, "release", package.name).exists(), not corrupt)


if __name__ == "__main__":
    unittest.main(verbosity=2)
