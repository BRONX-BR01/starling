from contextlib import redirect_stdout
import copy
import io
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from tools.ci import compare_sunny_gate as shadow
from tools.ci import sunny_gate


BASE, HEAD, MERGE, TREE = (letter * 40 for letter in "abcd")
POLICY_PATH = Path(__file__).resolve().parents[1] / "tools/ci/sunny-gate-policy.json"


def dispatch():
    policy = json.loads(POLICY_PATH.read_text(encoding="utf-8"))
    return policy | {"policy_ref": "e" * 40, "toolchain_digest": "a" * 64, "inputs_digest": "b" * 64}


def attempt(*, heavy=False, failure=None):
    active = {"changes", "verify-static"}
    active.update(("lint", "verify") if heavy or failure == "changes" else ("format",))
    source = {"event": "pull_request", "workflow_id": shadow.WORKFLOW_ID, "path": shadow.WORKFLOW,
              "app_id": shadow.ACTIONS_APP, "run_id": 35, "run_attempt": 2, "repo": shadow.REPO,
              "github_repo_id": shadow.REPO_ID, "target": shadow.TARGET, "pr": 123, "base": BASE, "head": HEAD,
              "merge": MERGE, "checked_tree": TREE, "heavy": heavy, "cancelled": False, "generation": 3,
              "parity_harnesses": None}
    source["jobs"] = [
        {"name": name, "head_sha": HEAD, "run_id": 35, "run_attempt": 2, "status": "completed",
         "conclusion": ("failure" if name == failure else "success") if name in active else "skipped"}
        for name in shadow.CHECKS
    ]
    return source


def receipt(source, policy):
    data = {field: source[field] for field in ("repo", "github_repo_id", "pr", "target", "base", "head",
                                                "generation", "checked_tree")}
    data.update(kind="ci-gate", version=1, job="job-1", lease="lease-2", runner="runner-3", operator="person-4",
                image_digest="fixture-image", toolchain_digest=policy["toolchain_digest"],
                inputs_digest=policy["inputs_digest"],
                policy_digest=shadow.digest(policy, BASE, source["parity_harnesses"]))
    checks = shadow.CHECKS if source["parity_harnesses"] is None else (*shadow.CHECKS, shadow.PARITY)
    data["checks"] = [{"name": name, "outcome": "pass"} for name in checks]
    if source["parity_harnesses"] is not None:
        data["parity_harnesses"] = [{"name": name, "outcome": "pass"} for name in source["parity_harnesses"]]
    return data


class ActionsAttemptTests(unittest.TestCase):
    def verify(self, evidence, *, parents=None, workflow=None, merge_tree=TREE):
        objects = [parents or f"{MERGE} {BASE} {HEAD}", f"{merge_tree}\n{TREE}", workflow or shadow.WORKFLOW_BLOB]
        with patch.object(shadow, "git", side_effect=objects), patch.object(shadow.subprocess, "run") as run:
            result = shadow.verify_attempt(evidence)
        run.assert_called_once_with(["git", "merge-base", "--is-ancestor", BASE, HEAD], check=True, timeout=30)
        return result

    def test_light_heavy_and_failed_selection(self):
        self.assertEqual(self.verify(attempt()), {"changes": "pass", "verify-static": "pass", "format": "pass"})
        self.assertEqual(self.verify(attempt(heavy=True)),
                         {"changes": "pass", "verify-static": "pass", "lint": "pass", "verify": "pass"})
        self.assertEqual(self.verify(attempt(failure="changes"))["changes"], "fail")

    def test_requires_exact_base_head_tree_and_reviewed_workflow(self):
        for proof in ({"parents": f"{MERGE} {HEAD} {BASE}"}, {"workflow": "f" * 40}, {"merge_tree": "e" * 40}):
            with self.subTest(proof=proof), self.assertRaises(ValueError):
                self.verify(attempt(), **proof)

    def test_rejects_missing_duplicate_or_wrong_attempt_jobs(self):
        for mutation in ("missing", "duplicate", "different attempt", "different SHA", "neutral"):
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                source = attempt()
                if mutation == "missing":
                    source["jobs"].pop()
                elif mutation == "duplicate":
                    source["jobs"].append(source["jobs"][0])
                else:
                    field, value = {"different attempt": ("run_attempt", 1), "different SHA": ("head_sha", MERGE),
                                    "neutral": ("conclusion", "neutral")}[mutation]
                    source["jobs"][0][field] = value
                self.verify(source)

    def test_rejects_wrong_source_and_cancelled_run(self):
        for field, value in (("app_id", 123), ("event", "workflow_dispatch"), ("cancelled", True)):
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.verify(attempt() | {field: value})

    def test_sunny_only_jobs_and_signed_failures_report_separately(self):
        output = io.StringIO()
        with redirect_stdout(output):
            self.assertTrue(shadow.compare({"changes": "pass", "format": "fail"},
                                           {"changes": "pass", "format": "fail", "lint": "timeout"}))
            self.assertFalse(shadow.compare({"format": "fail"}, {"format": "pass"}))
        self.assertIn("Sunny only", output.getvalue())
        self.assertIn("DIFF", output.getvalue())


@unittest.skipUnless(shutil.which("ssh-keygen"), "OpenSSH SSHSIG tooling is unavailable")
class SignedReceiptTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.key = self.root / "key"
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", self.key], check=True)
        self.signers = self.root / "allowed_signers"
        self.signers.write_text("runner-3 namespaces=\"sunny-runner\" " + self.key.with_suffix(".pub").read_text())
        self.source = attempt()
        self.policy = dispatch()

    def sign(self, data, namespace="sunny-runner"):
        encoded = json.dumps(data).encode()
        signature = self.root / "payload.sig"
        signed = subprocess.run(["ssh-keygen", "-Y", "sign", "-n", namespace, "-f", self.key],
                                input=encoded, capture_output=True, check=True)
        signature.write_bytes(signed.stdout)
        return encoded, signature

    def check(self, data, signature):
        return shadow.verify_receipt(data, signature, self.signers, self.source, self.policy)

    def test_valid_receipt_and_tampering(self):
        payload, sig = self.sign(receipt(self.source, self.policy))
        self.assertEqual(self.check(payload, sig),
                         ("runner-3", {name: "pass" for name in shadow.CHECKS}, {}))
        with self.assertRaisesRegex(ValueError, "SSHSIG"):
            self.check(payload + b" ", sig)
        with self.assertRaisesRegex(ValueError, "SSHSIG"):
            self.check(*self.sign(receipt(self.source, self.policy), namespace="sunny-review"))

    def test_exact_revision_and_policy(self):
        for field, value in (("base", MERGE), ("head", MERGE), ("checked_tree", BASE), ("generation", 4),
                             ("policy_digest", "f" * 64), ("inputs_digest", "e" * 64)):
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.check(*self.sign(receipt(self.source, self.policy) | {field: value}))

    def test_reports_explicit_empty_and_named_parity_coverage(self):
        self.source["parity_harnesses"] = []
        self.assertEqual(self.check(*self.sign(receipt(self.source, self.policy)))[2], {})
        self.source["parity_harnesses"] = ["sculk"]
        data = receipt(self.source, self.policy)
        self.assertEqual(self.check(*self.sign(data))[2], {"sculk": "pass"})
        incomplete = copy.deepcopy(data)
        incomplete["parity_harnesses"].clear()
        with self.assertRaisesRegex(ValueError, "incomplete"):
            self.check(*self.sign(incomplete))
        data["parity_harnesses"][0]["outcome"] = "fail"
        with self.assertRaisesRegex(ValueError, "disagrees"):
            self.check(*self.sign(data))

    def test_unsigned_or_missing_job_is_invalid(self):
        data = receipt(self.source, self.policy)
        data["checks"].pop()
        with self.assertRaisesRegex(ValueError, "incomplete"):
            self.check(*self.sign(data))
        data["runner"] = "unapproved"
        with self.assertRaisesRegex(ValueError, "SSHSIG"):
            self.check(*self.sign(data))


class GateSelectionTests(unittest.TestCase):
    @patch.object(sunny_gate, "git", return_value=HEAD)
    @patch.object(sunny_gate.subprocess, "run")
    def test_heavy_selects_full_checks_for_exact_revision(self, run, _git):
        context = {"base": BASE, "head": HEAD, "body": None, "heavy": True}
        self.assertEqual(sunny_gate.selection(BASE, HEAD, context),
                         {"rust_required": True, "tooling_required": True})
        run.assert_called_once_with(["git", "merge-base", "--is-ancestor", BASE, HEAD], check=True)
        with self.assertRaisesRegex(ValueError, "metadata does not match"):
            sunny_gate.selection(MERGE, HEAD, context)

    @patch.object(sunny_gate, "git", return_value=HEAD)
    @patch.object(sunny_gate.subprocess, "run")
    def test_light_selection_reads_exact_commits(self, _run, _git):
        from tools.ci import rust_changes

        context = {"base": BASE, "head": HEAD, "body": "", "heavy": False}
        required = {"rust_required": False, "tooling_required": True}
        with patch.object(rust_changes, "ROOT"), patch.object(rust_changes, "gated_helpers"), \
                patch.object(rust_changes, "changed_entries", return_value=[("M", "README.md")]) as diff, \
                patch.object(rust_changes, "selections", return_value=required), patch.object(sunny_gate.sys, "path", []):
            self.assertEqual(sunny_gate.selection(BASE, HEAD, context), required)
        diff.assert_called_once_with(BASE, HEAD)


if __name__ == "__main__":
    unittest.main()
