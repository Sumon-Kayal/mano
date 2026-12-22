#!/usr/bin/env python3
"""Exercise Mano's release planner, package checks and publisher without GitHub credentials."""
import hashlib
import json
import os
from pathlib import Path
import shlex
import subprocess
import tempfile
import unittest

import yaml


WORKFLOW = Path(__file__).resolve().parents[1] / "workflows/mano-release.yml"
# Keep 'on' and boolean inputs as their original strings.
RELEASE = yaml.load(WORKFLOW.read_text(encoding="utf-8"), Loader=yaml.BaseLoader)
JOBS = RELEASE["jobs"]
INPUTS = RELEASE["on"]["workflow_dispatch"]["inputs"]
PLAN = next(s["run"] for s in JOBS["plan"]["steps"] if s.get("id") == "targets")
COLLECT = next(s["run"] for s in JOBS["publish"]["steps"] if "LINUX_TARGETS" in s.get("env", {}))
PUBLISH = next(s for s in JOBS["publish"]["steps"] if "BUILD_SHA" in s.get("env", {}))
LINUX = ["ubuntu-24.04", "ubuntu-latest", "debian-latest"]


def run_step(script, directory, command=None, **inputs):
    return subprocess.run(command or ["bash", "-eo", "pipefail"], input=script, cwd=directory,
                          env={"PATH": os.environ["PATH"], **inputs}, text=True,
                          capture_output=True, timeout=10)


class ReleaseTests(unittest.TestCase):
    def plan(self, target="All", tag="", event="workflow_dispatch", valid=True,
             linux_runner="", windows_runner="", windows_ci=False):
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp, "outputs")
            result = run_step(PLAN, tmp, GITHUB_OUTPUT=output, GITHUB_EVENT_NAME=event,
                              TARGET=target, TAG=tag, LINUX_RUNNER=linux_runner,
                              WINDOWS_RUNNER=windows_runner, WINDOWS_CI=str(windows_ci).lower())
            if not valid:
                self.assertNotEqual(result.returncode, 0)
                return
            self.assertEqual(result.returncode, 0, result.stderr)
            return dict(line.split("=", 1) for line in output.read_text().splitlines())

    def test_selected_branches_cannot_access_shared_caches(self):
        for name, job in JOBS.items():
            with self.subTest(job=name):
                self.assertEqual(job.get("cache-mode", RELEASE.get("cache-mode")), "none")

    def test_manual_publishing_and_downloads(self):
        triggers = RELEASE["on"]
        self.assertNotIn("push", triggers)
        inputs = triggers["workflow_dispatch"]["inputs"]
        self.assertEqual(inputs["architecture"]["default"], "All")
        self.assertEqual(inputs["release_tag"]["default"], "")
        self.assertIn("github.event_name == 'workflow_dispatch'", JOBS["publish"]["if"])
        self.assertIn("inputs.release_tag != ''", JOBS["publish"]["if"])
        for job in (JOBS["linux"], JOBS["termux"], JOBS["windows"]):
            steps = job["steps"]
            upload = next(s for s in steps if s.get("id") == "upload")
            self.assertEqual(upload["with"]["retention-days"], "3")
            self.assertTrue(any("steps.upload.outputs.artifact-url" in str(s) for s in steps))

    def test_release_dependencies_are_pinned(self):
        for job in JOBS.values():
            for step in job["steps"]:
                if "uses" in step:
                    self.assertRegex(step["uses"], r"^[^@]+@[0-9a-f]{40}$")
        termux = JOBS["termux"]
        self.assertRegex(termux["env"]["TERMUX_PACKAGES_SHA"], r"^[a-f0-9]{40}$")
        self.assertRegex(termux["env"]["TERMUX_BUILDER_IMAGE_NAME"], r"@sha256:[a-f0-9]{64}$")
        recipe = next(s["run"] for s in termux["steps"] if "git init" in s.get("run", ""))
        self.assertIn('origin "$TERMUX_PACKAGES_SHA"', recipe)
        self.assertIn('rev-parse HEAD)" = "$TERMUX_PACKAGES_SHA"', recipe)

    def test_only_publication_queues_by_tag(self):
        group = RELEASE["concurrency"]["group"]
        self.assertIn("github.run_id", group)
        self.assertNotIn("release_tag", group)
        queue = JOBS["publish"]["concurrency"]
        self.assertIn("inputs.release_tag", queue["group"])
        self.assertEqual(queue["queue"], "max")
        self.assertNotIn("cancel-in-progress", queue)
        self.assertTrue(any(s.get("if") == "failure()" and "72 hours" in s.get("run", "")
                            for s in JOBS["publish"]["steps"]))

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
                    linux = [build["target"] for build in json.loads(outputs["linux"])]
                    self.assertEqual((linux, outputs["termux"],
                                      outputs["windows"]), expected)

    def test_manual_runner_selection(self):
        self.assertEqual(INPUTS["linux_runner"]["default"], "auto")
        self.assertEqual(INPUTS["windows_runner"]["default"], "windows-latest")
        for host in INPUTS["linux_runner"]["options"]:
            with self.subTest(host=host):
                plan = self.plan(linux_runner=host)
                fallback = "ubuntu-latest" if host == "auto" else host
                self.assertEqual(plan["linux_runner"], fallback)
                matrix = json.loads(plan["linux"])
                self.assertEqual([m["target"] for m in matrix], LINUX)
                for build in matrix:
                    target = build["target"]
                    runner = target if host == "auto" and target != "debian-latest" else fallback
                    self.assertEqual(build["runner"], runner)
                    self.assertEqual(build["image"], "" if runner == target else target.replace("-", ":"))
        for host in INPUTS["windows_runner"]["options"]:
            with self.subTest(host=host):
                plan = self.plan(windows_runner=host, linux_runner="ubuntu-24.04")
                self.assertEqual(plan["windows_runner"], host)
                self.assertEqual(plan["linux_runner"], "ubuntu-24.04")
        self.assertEqual(JOBS["linux"]["runs-on"], "${{ matrix.runner }}")
        self.assertEqual(JOBS["linux"]["container"], "${{ matrix.image }}")
        for job in ("termux", "regression", "windows-source"):
            self.assertEqual(JOBS[job]["runs-on"], "${{ needs.plan.outputs.linux_runner }}")
        self.assertEqual(JOBS["windows"]["runs-on"], "${{ needs.plan.outputs.windows_runner }}")
        for invalid in ("self-hosted", "windows-2022", "ubuntu-latest\nwindows=true"):
            self.plan(linux_runner=invalid, valid=False)
        for invalid in ("self-hosted", "ubuntu-latest", "windows-latest\ntermux=true"):
            self.plan(windows_runner=invalid, valid=False)

    def test_windows_release_and_ci_use_the_same_build(self):
        ci = yaml.load(WORKFLOW.with_name("test-builder.yml").read_text(encoding="utf-8"),
                       Loader=yaml.BaseLoader)
        call = ci["jobs"]["windows"]
        self.assertEqual(call["uses"], "./.github/workflows/mano-release.yml")
        self.assertEqual(call["with"], {"windows_ci": "true"})
        self.assertEqual(set(RELEASE["on"]["workflow_call"]["inputs"]), {"windows_ci"})
        for event in ("push", "merge_group", "pull_request", "workflow_dispatch"):
            plan = self.plan(event=event, target="", windows_ci=True)
            self.assertEqual((plan["linux"], plan["termux"], plan["windows"]), ("[]", "false", "true"))
            self.assertEqual(plan["windows_runner"], "windows-latest")
        for name, job in JOBS.items():
            if name != "publish":
                self.assertEqual(job.get("permissions", RELEASE["permissions"]), {"contents": "read"})
        self.assertIn("!inputs.windows_ci", JOBS["publish"]["if"])
        self.assertEqual(JOBS["plan"]["outputs"]["windows"], "${{ steps.targets.outputs.windows }}")
        self.assertEqual(JOBS["windows-source"]["if"], "needs.plan.outputs.windows == 'true'")
        self.assertEqual(JOBS["windows"]["needs"], ["plan", "windows-source"])
        self.assertIn("windows", JOBS["publish"]["needs"])
        self.assertIn("needs.windows.result == 'success'", JOBS["publish"]["if"])
        steps = JOBS["windows"]["steps"]
        upload = next(s for s in steps if s.get("id") == "upload")
        self.assertEqual(upload["with"]["name"], "mano-windows-x86_64")
        self.assertTrue(any("test-windows.py" in s.get("run", "") for s in steps[:steps.index(upload)]))

    def test_all_builds_use_the_dispatch_commit(self):
        # GitHub's branch picker already selects the workflow and its source.
        self.assertNotIn("branch", RELEASE["on"]["workflow_dispatch"]["inputs"])
        for name in ("plan", "linux", "regression", "termux", "windows-source"):
            with self.subTest(job=name):
                job = JOBS[name]
                refs = [s["with"]["ref"] for s in job["steps"]
                        if s.get("uses", "").startswith("actions/checkout@")]
                self.assertEqual(refs, ["${{ github.sha }}"])
        publish = next(s for s in JOBS["publish"]["steps"] if "BUILD_SHA" in s.get("env", {}))
        self.assertEqual(publish["env"]["BUILD_SHA"], "${{ github.sha }}")

    def test_pr_targets_and_invalid_input(self):
        pr = self.plan(event="pull_request", target="")
        self.assertEqual([build["target"] for build in json.loads(pr["linux"])], LINUX[:2])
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
        for target in INPUTS["architecture"]["options"]:
            plan = self.plan(target)
            names = {"mano-" + b["target"] + "-x86_64" for b in json.loads(plan["linux"])}
            if plan["termux"] == "true":
                names.add("mano-termux-aarch64")
            if plan["windows"] == "true":
                names.add("mano-windows-x86_64")
            for corrupt in (False, True):
                with self.subTest(target=target, corrupt=corrupt), tempfile.TemporaryDirectory() as tmp:
                    expected = set()
                    for artifact, files in packages.items():
                        if artifact not in names:
                            continue
                        # download-artifact v8 only adds per-artifact folders for multiple matches.
                        folder = Path(tmp, "artifacts")
                        if len(names) > 1:
                            folder /= artifact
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
                    result = run_step(COLLECT, tmp, GITHUB_WORKSPACE=tmp, VERSION="9.4-mano",
                                      LINUX_TARGETS=plan["linux"],
                                      TERMUX=plan["termux"], WINDOWS=plan["windows"])
                    self.assertEqual(result.returncode == 0, not corrupt, result.stderr)
                    if corrupt:
                        self.assertFalse(Path(tmp, "release", package.name).exists())
                    else:
                        self.assertEqual(set(os.listdir(Path(tmp, "release"))), expected)

    def test_reject_mislabeled_packages_with_valid_checksums(self):
        ubuntu = "mano-ubuntu-24.04-x86_64.tar.gz"
        cases = [
            (["ubuntu-24.04", "debian-latest"], {LINUX[0]: [ubuntu], LINUX[2]: [ubuntu]}),
            (["ubuntu-24.04", "ubuntu-24.04"], {LINUX[0]: [ubuntu]}),
            (["ubuntu-latest"], {LINUX[1]: ["mano-9.3-mano.tar.gz", "mano-ubuntu-latest-x86_64.tar.gz"]}),
            (["debian-latest"], {LINUX[2]: ["mano-debian-latest-x86_64.tar.gz", "notes.txt"]}),
        ]
        for targets, artifacts in cases:
            with self.subTest(targets=targets), tempfile.TemporaryDirectory() as tmp:
                for target, names in artifacts.items():
                    folder = Path(tmp, "artifacts", f"mano-{target}-x86_64")
                    folder.mkdir(parents=True)
                    for name in names:
                        (folder / name).write_text(target)
                    sums = subprocess.check_output(["sha256sum", "--", *names], cwd=folder)
                    (folder / "SHA256SUMS").write_bytes(sums)
                result = run_step(COLLECT, tmp, GITHUB_WORKSPACE=tmp, VERSION="9.4-mano",
                                  LINUX_TARGETS=json.dumps([{"target": t} for t in targets]),
                                  TERMUX="false", WINDOWS="false")
                self.assertNotEqual(result.returncode, 0)
                if len(targets) == 2:
                    self.assertEqual(Path(tmp, "release", ubuntu).read_text(), LINUX[0])


# A CLI double keeps the real Git remote and publication script isolated from GitHub.
FAKE_GH = r"""#!/usr/bin/env python3
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
from urllib.parse import parse_qs, urlsplit

_, cmd, path, *args = sys.argv
assert cmd == "api"
method = args[args.index("--method") + 1] if "--method" in args else "GET"
fields = dict(args[i + 1].split("=", 1) for i, flag in enumerate(args) if flag in ("-F", "-f"))
base = "repos/owner/origin/releases"
endpoint = base + "/71"
tag, sha, fault = (os.environ[k] for k in ("TAG", "BUILD_SHA", "INTERRUPT"))
store = Path("metadata")
release = json.loads(store.read_text()) if store.exists() else None

def record(action):
    with open("calls", "a") as log:
        print(action, file=log)

def move_tag():
    subprocess.check_call(["git", "-C", "owner/origin.git", "tag", "-f", tag, "HEAD"],
                          stdout=subprocess.DEVNULL)

def pages(items):
    assert "--paginate" in args and "--slurp" in args
    print(json.dumps([items[:1], items[1:]]))

if method == "GET":
    if path == base + "?per_page=100":
        if fault == "lookup":
            print("release not found", file=sys.stderr)
            sys.exit(1)
        if fault == "malformed":
            print("[]")
            sys.exit(0)
        pages([{"tag_name": "different"}] + ([release] if release else []))
    elif path == endpoint:
        print(json.dumps(release))
    elif path == endpoint + "/assets?per_page=100":
        pages(release["assets"])
    else:
        sys.exit("Unexpected GET " + path)
    sys.exit(0)

if method == "POST" and path == "repos/owner/origin/git/refs":
    assert fields == {"ref": "refs/tags/" + tag, "sha": sha}
    record("create tag")
    if fault == "tag":
        move_tag()
    subprocess.check_call(["git", "-C", "owner/origin.git", "tag", tag, sha])
    print("{}")
    sys.exit(0)
elif method == "POST" and path == base:
    assert not release and fields["draft"] == "true"
    assert fields["tag_name"] == tag and fields["target_commitish"] == sha
    assert fields["body"] == "<!-- mano-release 101 -->"
    record("create draft")
    if fault == "create":
        move_tag()
    release = {"id": 71, "tag_name": tag, "draft": True, "body": fields["body"], "assets": []}
elif method == "POST" and path.startswith("https://uploads.github.com/" + endpoint + "/assets?"):
    name = parse_qs(urlsplit(path).query)["name"][0]
    asset = Path(args[args.index("--input") + 1])
    assert asset == Path("release", name) and "Content-Type: application/octet-stream" in args
    assert all(a["name"] != name for a in release["assets"])
    record("upload " + name)
    if fault == "partial" and release["assets"]:
        sys.exit("simulated interruption")
    if fault == "upload":
        move_tag()
    if fault == "extra" and not release["assets"]:
        release["assets"].append({"name": "unrelated.txt"})
    if fault == "marker":
        release["body"] = "another draft"
    if fault == "status":
        release["draft"] = False
    if fault == "id":
        release["id"] = 72
    if fault == "retag":
        release["tag_name"] = "changed"
    digest = "sha256:" + hashlib.sha256(asset.read_bytes()).hexdigest()
    if fault == "corrupt":
        digest = "sha256:" + "0" * 64
    if fault != "missing":
        release["assets"].append({"name": name, "state": "uploaded", "digest": digest})
elif method == "PATCH" and path == endpoint:
    assert fields == {"draft": "false", "tag_name": tag} and release["draft"]
    record("publish")
    release["draft"] = False
else:
    sys.exit("Unexpected write " + path)

store.write_text(json.dumps(release))
print(json.dumps(release))
"""


class PublishTests(unittest.TestCase):
    """Use real local tags and simulate only the GitHub REST service."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        gh = self.root / "gh"
        gh.write_text(FAKE_GH)
        gh.chmod(0o755)
        self.repo = self.root / "owner/origin.git"
        self.repo.mkdir(parents=True)
        self.git("init", "-q")
        self.git("config", "user.name", "Release Test")
        self.git("config", "user.email", "test@example.invalid")
        self.git("commit", "-q", "--allow-empty", "-m", "built")
        self.sha = self.git("rev-parse", "HEAD")
        self.git("commit", "-q", "--allow-empty", "-m", "other")
        self.tag = "release/9.4"
        self.release = self.root / "metadata"
        self.calls = self.root / "calls"
        assets = self.root / "release"
        assets.mkdir()
        self.package = assets / "mano.tar.gz"
        self.package.write_bytes(b"package")
        self.digest = hashlib.sha256(self.package.read_bytes()).hexdigest()
        (assets / "SHA256SUMS-mano").write_text(f"{self.digest}  mano.tar.gz\n")

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.repo, text=True).strip()

    def existing(self, assets, draft=False, body=""):
        self.release.write_text(json.dumps({"id": 71, "tag_name": self.tag, "draft": draft,
                                            "body": body, "assets": assets}))

    def publish(self, *, interrupt="", success=True):
        self.calls.write_text("")
        command = shlex.split(PUBLISH["shell"].replace("{0}", "-"))
        result = run_step(PUBLISH["run"], self.root, command=command, GH_REPO="owner/origin",
                          PATH=str(self.root) + os.pathsep + os.environ["PATH"],
                          GITHUB_SERVER_URL=str(self.root), BUILD_SHA=self.sha, TAG=self.tag,
                          GITHUB_RUN_ID="101", INTERRUPT=interrupt, GIT_ALLOW_PROTOCOL="file")
        self.assertEqual(result.returncode == 0, success, result.stdout + result.stderr)
        return self.calls.read_text().splitlines()

    def test_new_release_stages_assets_before_publishing(self):
        self.assertEqual(self.publish(), ["create tag", "create draft", "upload SHA256SUMS-mano",
                                          "upload mano.tar.gz", "publish"])
        self.assertEqual(self.git("rev-parse", self.tag), self.sha)

    def test_lookup_error_does_not_create_a_release(self):
        for fault in ("lookup", "malformed"):
            with self.subTest(fault=fault):
                self.assertEqual(self.publish(interrupt=fault, success=False), [])
                self.assertEqual(self.git("tag", "--list"), "")

    def test_concurrent_push_cannot_be_overwritten(self):
        self.assertEqual(self.publish(interrupt="tag", success=False), ["create tag"])
        self.assertEqual(self.git("rev-parse", self.tag), self.git("rev-parse", "HEAD"))

    def test_changed_tag_during_creation_stops_before_upload(self):
        self.assertEqual(self.publish(interrupt="create", success=False), ["create tag", "create draft"])

    def test_changed_tag_during_upload_keeps_draft(self):
        calls = self.publish(interrupt="upload", success=False)
        self.assertIn("upload mano.tar.gz", calls)
        self.assertNotIn("publish", calls)

    def test_interrupted_draft_can_resume_on_the_same_run(self):
        self.assertNotIn("publish", self.publish(interrupt="partial", success=False))
        self.assertEqual(len(json.loads(self.release.read_text())["assets"]), 1)
        self.assertEqual(self.publish(), ["upload mano.tar.gz", "publish"])

    def test_wrong_tag_stops_before_writes(self):
        self.git("tag", self.tag, "HEAD")
        self.assertEqual(self.publish(success=False), [])

    def test_retry_skips_matching_assets_and_accepts_annotated_tags(self):
        self.git("tag", "-a", self.tag, self.sha, "-m", "release")
        self.existing([{"name": self.package.name, "state": "uploaded", "digest": f"sha256:{self.digest}"},
                       {"name": "another-platform.zip", "state": "uploaded"}])
        self.assertEqual(self.publish(), ["upload SHA256SUMS-mano"])
        self.assertEqual(self.publish(), [])

    def test_unverified_asset_blocks_all_uploads(self):
        self.git("tag", self.tag, self.sha)
        for state, digest in (("uploaded", "sha256:" + "0" * 64), ("uploaded", None),
                              ("starter", f"sha256:{self.digest}")):
            with self.subTest(state=state, digest=digest):
                self.existing([{"name": self.package.name, "state": state, "digest": digest}])
                self.assertEqual(self.publish(success=False), [])

    def test_unrelated_draft_is_untouched(self):
        self.git("tag", self.tag, self.sha)
        self.existing([], draft=True, body="Work in progress")
        self.assertEqual(self.publish(success=False), [])

    def test_resume_refuses_an_extra_draft_asset_before_upload(self):
        self.publish(interrupt="partial", success=False)
        draft = json.loads(self.release.read_text())
        draft["assets"].append({"name": "unrelated.txt", "state": "uploaded"})
        self.release.write_text(json.dumps(draft))
        self.assertEqual(self.publish(success=False), [])

    def test_remote_changes_after_upload_block_publication(self):
        self.git("tag", self.tag, self.sha)
        for fault in ("extra", "corrupt", "missing", "marker", "status", "id", "retag"):
            with self.subTest(fault=fault):
                self.existing([], draft=True, body="<!-- mano-release 101 -->")
                calls = self.publish(interrupt=fault, success=False)
                self.assertIn("upload mano.tar.gz", calls)
                self.assertNotIn("publish", calls)


if __name__ == "__main__":
    unittest.main(verbosity=2)
