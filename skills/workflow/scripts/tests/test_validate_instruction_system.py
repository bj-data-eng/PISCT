#!/usr/bin/env python3
"""Focused tests for the deterministic instruction-system validator."""

from __future__ import annotations

import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path


SCRIPT = Path(__file__).parents[1] / "validate_instruction_system.py"

WORKER_SCHEMA = """\
SURGEIST_TASK_RESULT
task_path: <complete canonical hierarchy task path or stable brief id>
brief_sha256: <sha256: plus 64 lowercase hexadecimal characters or not_applicable>
status: IMPLEMENTED | BLOCKED
repository: <absolute path>
assignment_base_sha: <full Git commit SHA>
assignment_head_sha: <full Git commit SHA>
assignment_span: <full base SHA>..<full head SHA>
commits:
- <full SHA and subject, or none>
red_evidence:
- <command, expected failure or not_applicable reason, and exit status>
green_evidence:
- <command, result or not_applicable reason, and exit status>
additional_checks:
- <command, result or not_applicable reason, and exit status>
api_effect: <additive, breaking, internal_only, or none; affected entry points>
dependency_feature_effect: <none or exact details>
generated_artifact_effect: <none or exact details>
unsafe_check: no executable unsafe introduced or retained
diff_scope: <changed files and intent, or none>
git_status: <exact short status>
blocker: <none or exact blocker>
"""

REVIEW_SCHEMA = """\
SURGEIST_REVIEW_RESULT
verdict: CLEAN | NOT CLEAN
scope: <artifact path and digest, exact full-SHA range, or finding id>
reviewed_sha: <full Git commit SHA or not_applicable>
evidence:
- <command or inspected surface and result>
findings:
- none
verification: <checks run and exact inspection limits>
blocker: <none or next mandatory coordinator action>
"""

FINDING_SCHEMA = """\
- severity: P0 | P1 | P2 | P3
  title: <short title>
  location: <tight file:line or artifact clause>
  violated_contract: <exact requirement>
  evidence: <specific observed fact>
  consequence: <observable failure or missing proof>
  required_correction: <smallest required outcome>
"""

PROFILE_ROUTES = {
    "surgeist-worker": "worker",
    "surgeist-planning-reviewer": "review",
    "surgeist-task-reviewer": "review",
    "surgeist-holistic-reviewer": "review",
    "surgeist-adjudicator": "review",
    "surgeist-root-integration-reviewer": "review",
    "surgeist-sprawl-reviewer": "sprawl-review",
    "surgeist-sprawl-sub-reviewer": "sprawl-review",
    "surgeist-instruction-reviewer": "instruction-review",
}


def write(root: Path, relative: str, content: str) -> None:
    path = root / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(textwrap.dedent(content).lstrip(), encoding="utf-8")


def skill(name: str, body: str) -> str:
    body = textwrap.dedent(body)
    return (
        "---\n"
        f"name: {name}\n"
        f"description: Focused {name} fixture.\n"
        "---\n\n"
        f"# {name}\n\n{body.strip()}\n"
    )


def build_valid_tree(root: Path) -> None:
    write(
        root,
        "skills/worker/SKILL.md",
        skill(
            "worker",
            "The absolute unsafe prohibition applies.\n\n"
            f"```text\n{WORKER_SCHEMA}```\n\n"
            "Every field is required. `IMPLEMENTED` requires a commit, applicable\n"
            "GREEN evidence, and `blocker: none`. `BLOCKED` permits an exact\n"
            "blocker and stopping evidence. Mechanical work may use\n"
            "`not_applicable` evidence with a reason.\n",
        ),
    )
    write(
        root,
        "skills/review/SKILL.md",
        skill(
            "review",
            f"```text\n{REVIEW_SCHEMA}```\n\n"
            "A not-clean finding has this order:\n\n"
            f"```text\n{FINDING_SCHEMA}```\n\n"
            "`CLEAN` requires no findings and no blocker. `NOT CLEAN` requires\n"
            "one complete finding and an exact blocker. Malformed or mixed\n"
            "A malformed result fails closed as NOT CLEAN and requires a fresh\n"
            "reviewer.\n",
        ),
    )
    write(
        root,
        "skills/sprawl-review/SKILL.md",
        skill(
            "sprawl-review",
            """\
            ```text
            SURGEIST_SPRAWL_PARTITION
            status: EVIDENCE
            ```

            ```text
            SURGEIST_SPRAWL_REVIEW
            status: CLEAN
            ```
            """,
        ),
    )
    write(
        root,
        "skills/git-commits/SKILL.md",
        skill(
            "git-commits",
            """\
            ```text
            SURGEIST_COMMIT_RESULT
            status: VALID
            ```
            """,
        ),
    )
    write(
        root,
        "skills/instruction-review/SKILL.md",
        skill(
            "instruction-review",
            """\
            Remain read-only, do not delegate, and review instructions
            independently. Return the result owned by
            [`skills/review/SKILL.md`](../review/SKILL.md#return-contract).
            Use `$surgeist-agent:review`.
            """,
        ),
    )
    write(
        root,
        "skills/coordination/SKILL.md",
        skill(
            "coordination",
            """\
            The projection is the sole current execution state.
            Workspace -> Project -> Initiative -> Sequence -> Cycle -> Task.
            Every initiative has at least one sequence entity.
            Coordination is mandatory. Route transfers through
            [`handoff-contracts.md`](../workflow/references/handoff-contracts.md).
            """,
        ),
    )
    write(
        root,
        "skills/workflow/SKILL.md",
        skill(
            "workflow",
            """\
            Coordination is mandatory through `$surgeist-agent:coordination`.
            Implement with `$surgeist-agent:worker`; use a fresh
            `surgeist-task-reviewer` and a distinct fresh
            `surgeist-holistic-reviewer` through `$surgeist-agent:review`. Use
            mandatory named profiles with no generic fallback. Run
            `$surgeist-agent:sprawl-review` after every completed initiative. Use
            `$surgeist-agent:git-commits` for authored commits and perform
            Cargo-led initiative versioning through
            `$surgeist-agent:versioning`. Publish reviewed work and read remote
            main back. Never add or retain executable unsafe.

            Cross-repository results are owned by
            [`handoff-contracts.md`](references/handoff-contracts.md).
            """,
        ),
    )
    write(
        root,
        "skills/versioning/SKILL.md",
        skill("versioning", "Cargo is the package version authority."),
    )
    write(
        root,
        "skills/workflow/references/handoff-contracts.md",
        """\
        # Handoffs

        The worker return is owned by
        [`skills/worker/SKILL.md`](../../worker/SKILL.md#return-contract).

        ```text
        SURGEIST_HANDOFF: WORK_DIRECTIVE
        task: <path>
        ```

        ```text
        SURGEIST_HANDOFF: CRATE_CANDIDATE
        head: <sha>
        ```

        ```text
        SURGEIST_HANDOFF: BLOCKER
        reason: <reason>
        ```

        ```text
        SURGEIST_HANDOFF: ROOT_PROMOTION
        head: <sha>
        ```
        """,
    )
    write(
        root,
        "skills/workflow/references/review-rubrics.md",
        """\
        # Review Rubrics

        Criteria only. Return the result owned by
        [`skills/review/SKILL.md`](../../review/SKILL.md#return-contract).
        """,
    )

    for skill_name in (
        "worker",
        "review",
        "sprawl-review",
        "git-commits",
        "instruction-review",
        "coordination",
        "workflow",
        "versioning",
    ):
        write(
            root,
            f"skills/{skill_name}/agents/openai.yaml",
            f"""\
            interface:
              display_name: "{skill_name}"
              short_description: "Focused {skill_name} fixture"
              default_prompt: "Use $surgeist-agent:{skill_name} for this task."
            """,
        )

    for profile_name, route in PROFILE_ROUTES.items():
        extra = ""
        model = "worker-fixture" if profile_name == "surgeist-worker" else "review-fixture"
        if profile_name == "surgeist-instruction-reviewer":
            extra = (
                "Remain read-only. Do not coordinate, implement, publish, mutate "
                "telemetry, or spawn another agent."
            )
        sandbox_mode = (
            "read-only"
            if profile_name == "surgeist-instruction-reviewer"
            else "workspace-write"
        )
        write(
            root,
            f".codex/agents/{profile_name}.toml",
            f'''\
            name = "{profile_name}"
            description = "Focused fixture profile."
            model = "{model}"
            model_reasoning_effort = "fixture-setting"
            sandbox_mode = "{sandbox_mode}"

            developer_instructions = """
            Use `$surgeist-agent:{route}` for every assignment. Treat the scoped
            prompt as the entire context. Do not use a generic profile. {extra}
            """
            ''',
        )

    write(
        root,
        "README.md",
        """\
        # Fixture

        - [Coordination](docs/coordination-model.md)
        - [Storage](docs/storage-and-history.md)
        - [MCP](docs/mcp-reference.md)
        - [Dashboard](docs/dashboard-and-launcher.md)
        """,
    )
    for document in (
        "coordination-model.md",
        "storage-and-history.md",
        "mcp-reference.md",
        "dashboard-and-launcher.md",
    ):
        write(root, f"docs/{document}", f"# {document}\n")


class ValidateInstructionSystemTests(unittest.TestCase):
    def run_validator(self, root: Path) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, str(SCRIPT), str(root)],
            check=False,
            capture_output=True,
            text=True,
        )

    def test_valid_tree_passes(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            build_valid_tree(root)

            result = self.run_validator(root)

            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertEqual(result.stdout, "instruction system validation passed\n")

    def test_duplicate_result_schema_reports_owner_and_duplicate(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            build_valid_tree(root)
            write(
                root,
                "skills/workflow/references/duplicate.md",
                f"```text\n{WORKER_SCHEMA}```\n",
            )

            result = self.run_validator(root)

            self.assertNotEqual(result.returncode, 0)
            self.assertIn("skills/worker/SKILL.md", result.stdout)
            self.assertIn(
                "skills/workflow/references/duplicate.md",
                result.stdout,
            )

    def test_absent_duplicate_malformed_and_misrouted_profiles_fail(self) -> None:
        mutations = {
            "absent": lambda root: (
                root / ".codex/agents/surgeist-task-reviewer.toml"
            ).unlink(),
            "duplicate": lambda root: write(
                root,
                ".codex/agents/duplicate.toml",
                (
                    root / ".codex/agents/surgeist-task-reviewer.toml"
                ).read_text(encoding="utf-8"),
            ),
            "malformed": lambda root: write(
                root,
                ".codex/agents/surgeist-task-reviewer.toml",
                'name = "surgeist-task-reviewer"\nmodel = [\n',
            ),
            "misrouted": lambda root: write(
                root,
                ".codex/agents/surgeist-task-reviewer.toml",
                (
                    root / ".codex/agents/surgeist-task-reviewer.toml"
                )
                .read_text(encoding="utf-8")
                .replace("$surgeist-agent:review", "$surgeist-agent:worker"),
            ),
        }
        for name, mutate in mutations.items():
            with self.subTest(name=name), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                build_valid_tree(root)
                mutate(root)

                result = self.run_validator(root)

                self.assertNotEqual(result.returncode, 0)
                self.assertIn("profile", result.stdout.lower())

    def test_broken_first_hop_reference_and_owner_route_fail(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            build_valid_tree(root)
            write(
                root,
                "skills/workflow/references/review-rubrics.md",
                """\
                # Review Rubrics

                Criteria only. See
                [`missing.md`](missing.md#return-contract).
                """,
            )

            result = self.run_validator(root)

            self.assertNotEqual(result.returncode, 0)
            self.assertIn("missing.md", result.stdout)
            self.assertIn("skills/review/SKILL.md", result.stdout)

    def test_runtime_coupling_classes_fail(self) -> None:
        tokens = (
            "fork_context",
            "agent_type",
            "wait_agent",
            "timeout_ms",
            "gpt-9-fixture",
            "model_reasoning_effort = fixture-setting",
            "wait for 15 minutes",
        )
        for token in tokens:
            with self.subTest(token=token), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                build_valid_tree(root)
                workflow = root / "skills/workflow/SKILL.md"
                workflow.write_text(
                    workflow.read_text(encoding="utf-8") + token + "\n",
                    encoding="utf-8",
                )

                result = self.run_validator(root)

                self.assertNotEqual(result.returncode, 0)
                self.assertIn("runtime-neutral", result.stdout)

    def test_mutable_planning_state_classes_fail(self) -> None:
        tokens = (
            "administrative-status",
            "status-only commit",
            "cycle-plan status",
            "planning status",
        )
        for token in tokens:
            with self.subTest(token=token), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                build_valid_tree(root)
                gate = root / "skills/workflow/references/canonical-gate.md"
                write(root, str(gate.relative_to(root)), f"# Gate\n\n{token}\n")

                result = self.run_validator(root)

                self.assertNotEqual(result.returncode, 0)
                self.assertIn("projection-state", result.stdout)


if __name__ == "__main__":
    unittest.main()
