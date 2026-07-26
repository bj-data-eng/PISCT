#!/usr/bin/env python3
"""Check the finite structural invariants of the Surgeist instruction system."""

from __future__ import annotations

import ast
import re
import sys
import tomllib
from collections import defaultdict, deque
from pathlib import Path


OWNERS = {
    "SURGEIST_TASK_RESULT": "skills/worker/SKILL.md",
    "SURGEIST_REVIEW_RESULT": "skills/review/SKILL.md",
    "SURGEIST_SPRAWL_PARTITION": "skills/sprawl-review/SKILL.md",
    "SURGEIST_SPRAWL_REVIEW": "skills/sprawl-review/SKILL.md",
    "SURGEIST_COMMIT_RESULT": "skills/git-commits/SKILL.md",
    "SURGEIST_HANDOFF: WORK_DIRECTIVE": "skills/workflow/references/handoff-contracts.md",
    "SURGEIST_HANDOFF: CRATE_CANDIDATE": "skills/workflow/references/handoff-contracts.md",
    "SURGEIST_HANDOFF: BLOCKER": "skills/workflow/references/handoff-contracts.md",
    "SURGEIST_HANDOFF: ROOT_PROMOTION": "skills/workflow/references/handoff-contracts.md",
}
WORKER_FIELDS = (
    "task_path", "brief_sha256", "status", "repository", "assignment_base_sha",
    "assignment_head_sha", "assignment_span", "commits", "red_evidence",
    "green_evidence", "additional_checks", "api_effect",
    "dependency_feature_effect", "generated_artifact_effect", "unsafe_check",
    "diff_scope", "git_status", "blocker",
)
REVIEW_FIELDS = (
    "verdict", "scope", "reviewed_sha", "evidence", "findings", "verification",
    "blocker",
)
FINDING_FIELDS = (
    "severity", "title", "location", "violated_contract", "evidence",
    "consequence", "required_correction",
)
PROFILES = {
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
RUNTIME = (
    ("runtime request field", r"\b(?:fork_context|agent_type|subagent_type|timeout_ms)\b"),
    ("runtime lifecycle method", r"\b(?:spawn_agent|wait_agent|close_agent|resume_agent|send_input)\b"),
    ("model identifier", r"\bgpt-[0-9][A-Za-z0-9_.+-]*"),
    (
        "reasoning configuration value",
        r"\bmodel_reasoning_effort\b|\breasoning\b",
    ),
    (
        "fixed wait choreography",
        r"\b(?:wait|poll|sleep)\b.{0,24}\b\d+(?:[_.]\d+)*\s*"
        r"(?:ms|milliseconds?|seconds?|minutes?|hours?)\b",
    ),
)
MUTABLE_STATE = (
    r"\badministrative-status\b", r"\bstatus-only\b",
    r"\bcycle-plan status\b", r"\bplanning status\b",
)
LINK = re.compile(r"\[[^\]]+\]\(([^)]+)\)")
BACKTICK_PATH = re.compile(
    r"`((?:\.\.?/|references/|skills/|docs/)[^`\n]+\.md(?:#[^`\n]+)?)`"
)
SKILL_ROUTE = re.compile(r"\$surgeist-agent:([a-z0-9-]+)")
FENCE = re.compile(r"```(?:text)?\n(.*?)```", re.S)


def shown(root: Path, path: Path) -> str:
    try:
        return path.relative_to(root).as_posix()
    except ValueError:
        return str(path)


def scalar(value: str) -> object:
    value = value.strip()
    return ast.literal_eval(value) if value.startswith(("'", '"')) else value


def parse_frontmatter(text: str) -> dict[str, object]:
    if not text.startswith("---\n") or "\n---\n" not in text[4:]:
        raise ValueError("missing YAML frontmatter delimiters")
    body = text[4:text.find("\n---\n", 4)]
    result: dict[str, object] = {}
    for line in body.splitlines():
        if not line.strip() or line.startswith((" ", "\t")) or ":" not in line:
            raise ValueError(f"unsupported frontmatter line {line!r}")
        key, value = line.split(":", 1)
        if key in result:
            raise ValueError(f"duplicate frontmatter key {key!r}")
        result[key] = scalar(value)
    return result


def parse_ui(text: str) -> dict[str, object]:
    lines = [line for line in text.splitlines() if line.strip()]
    if not lines or lines[0] != "interface:":
        raise ValueError("expected top-level interface mapping")
    result: dict[str, object] = {}
    for line in lines[1:]:
        match = re.fullmatch(r"  ([a-z_]+):\s*(.+)", line)
        if not match:
            raise ValueError(f"unsupported UI metadata line {line!r}")
        key, value = match.groups()
        if key in result:
            raise ValueError(f"duplicate interface key {key!r}")
        result[key] = scalar(value)
    return result


def validate_skills(
    root: Path, markdown: dict[str, str], errors: set[tuple[str, str, str]]
) -> None:
    required_ui = {"display_name", "short_description", "default_prompt"}
    for path in sorted(root.glob("skills/*/SKILL.md")):
        rel = shown(root, path)
        try:
            metadata = parse_frontmatter(markdown[rel])
        except (KeyError, SyntaxError, ValueError) as error:
            errors.add((rel, "skill-metadata", str(error)))
            continue
        if set(metadata) != {"name", "description"}:
            errors.add((rel, "skill-metadata", "frontmatter must contain only name and description"))
        if metadata.get("name") != path.parent.name:
            errors.add((rel, "skill-metadata", "name must match the skill directory"))
        if not isinstance(metadata.get("description"), str) or not metadata["description"].strip():
            errors.add((rel, "skill-metadata", "description must be nonempty text"))

        ui_path = path.parent / "agents/openai.yaml"
        ui_rel = shown(root, ui_path)
        try:
            ui = parse_ui(ui_path.read_text(encoding="utf-8"))
        except (OSError, UnicodeError, SyntaxError, ValueError) as error:
            errors.add((ui_rel, "skill-ui", str(error)))
            continue
        if set(ui) != required_ui:
            errors.add((ui_rel, "skill-ui", f"interface keys must be {sorted(required_ui)}"))
        route = f"$surgeist-agent:{path.parent.name}"
        if route not in str(ui.get("default_prompt", "")):
            errors.add((ui_rel, "skill-ui", f"default_prompt must invoke {route}"))


def validate_profiles(root: Path, errors: set[tuple[str, str, str]]) -> None:
    parsed: dict[str, list[tuple[str, dict[str, object]]]] = defaultdict(list)
    for path in sorted((root / ".codex/agents").glob("*.toml")):
        rel = shown(root, path)
        try:
            profile = tomllib.loads(path.read_text(encoding="utf-8"))
        except (OSError, UnicodeError, tomllib.TOMLDecodeError) as error:
            errors.add((rel, "profile", f"invalid TOML: {error}"))
            continue
        name = profile.get("name")
        if not isinstance(name, str):
            errors.add((rel, "profile", "name must be a string"))
            continue
        parsed[name].append((rel, profile))

    for name, entries in sorted(parsed.items()):
        if len(entries) > 1:
            errors.add((", ".join(path for path, _ in entries), "profile", f"duplicate profile name {name}"))
    review_baseline: tuple[object, object] | None = None
    planning = parsed.get("surgeist-planning-reviewer", [])
    if planning:
        review_baseline = (
            planning[0][1].get("model"),
            planning[0][1].get("model_reasoning_effort"),
        )
    for name, route in PROFILES.items():
        expected = f".codex/agents/{name}.toml"
        entries = parsed.get(name, [])
        if not entries:
            errors.add((expected, "profile", "mandatory profile is absent"))
            continue
        path, profile = entries[0]
        if path != expected:
            errors.add((path, "profile", f"mandatory profile must be registered at {expected}"))
        configuration = (profile.get("model"), profile.get("model_reasoning_effort"))
        if not all(isinstance(value, str) and value for value in configuration):
            errors.add((path, "profile", "model configuration fields must be nonempty strings"))
        if name != "surgeist-worker" and review_baseline and configuration != review_baseline:
            errors.add((path, "profile", "review profile configuration must match the checked-in planning-reviewer configuration"))
        token = f"$surgeist-agent:{route}"
        if token not in str(profile.get("developer_instructions", "")):
            errors.add((path, "profile", f"focused profile must route to {token}"))

    if parsed.get("surgeist-instruction-reviewer"):
        path, profile = parsed["surgeist-instruction-reviewer"][0]
        if profile.get("sandbox_mode") != "read-only":
            errors.add((path, "profile", "instruction reviewer sandbox must be read-only"))
        instructions = " ".join(str(profile.get("developer_instructions", "")).lower().split())
        for phrase in (
            "read-only", "do not coordinate", "implement", "publish",
            "mutate telemetry", "spawn another agent",
        ):
            if phrase not in instructions:
                errors.add((path, "profile", f"instruction reviewer boundary is missing {phrase!r}"))


def block_with(text: str, marker: str) -> str | None:
    return next(
        (block for block in FENCE.findall(text) if re.search(rf"(?m)^{re.escape(marker)}$", block)),
        None,
    )


def fields(block: str) -> tuple[str, ...]:
    return tuple(
        match.group(1) for line in block.splitlines()[1:]
        if (match := re.match(r"^([a-z][a-z0-9_]*):", line))
    )


def validate_contracts(
    markdown: dict[str, str], errors: set[tuple[str, str, str]]
) -> None:
    for marker, owner in OWNERS.items():
        locations = sorted(
            path for path, text in markdown.items()
            if re.search(rf"(?m)^{re.escape(marker)}$", text)
        )
        if locations != [owner]:
            found = ", ".join(locations) if locations else "none"
            errors.add((owner, "contract-owner", f"{marker} must appear only in its owner; found: {found}"))
            for duplicate in locations:
                if duplicate != owner:
                    errors.add((duplicate, "contract-owner", f"{marker} duplicates owner {owner}"))

    for marker, owner, expected in (
        ("SURGEIST_TASK_RESULT", "skills/worker/SKILL.md", WORKER_FIELDS),
        ("SURGEIST_REVIEW_RESULT", "skills/review/SKILL.md", REVIEW_FIELDS),
    ):
        block = block_with(markdown.get(owner, ""), marker)
        if block is None:
            errors.add((owner, "contract-schema", f"{marker} must be in a text fence"))
        elif fields(block) != expected:
            errors.add((owner, "contract-schema", f"{marker} fields must be ordered {list(expected)}"))

    review = markdown.get("skills/review/SKILL.md", "")
    finding = next((block for block in FENCE.findall(review) if block.startswith("- severity:")), "")
    finding_order = tuple(
        match.group(1) for line in finding.splitlines()
        if (match := re.match(r"^(?:- |  )([a-z][a-z0-9_]*):", line))
    )
    if finding_order != FINDING_FIELDS:
        errors.add(("skills/review/SKILL.md", "contract-schema", f"finding fields must be ordered {list(FINDING_FIELDS)}"))
    rules = (
        ("skills/worker/SKILL.md", ("Every field is required", "`IMPLEMENTED` requires", "`BLOCKED` permits")),
        ("skills/review/SKILL.md", ("`CLEAN` requires", "`NOT CLEAN` requires", "fails closed")),
    )
    for path, phrases in rules:
        for phrase in phrases:
            if phrase not in markdown.get(path, ""):
                errors.add((path, "contract-rules", f"missing conditional rule {phrase!r}"))


def resolve_target(root: Path, source: Path, raw: str) -> Path | None:
    target = raw.split("#", 1)[0]
    if not target or "://" in target or "<" in target or ">" in target:
        return None
    return root / target if target.startswith(("skills/", "docs/")) else source.parent / target


def build_graph(
    root: Path, markdown: dict[str, str], errors: set[tuple[str, str, str]]
) -> dict[str, set[str]]:
    graph: dict[str, set[str]] = defaultdict(set)
    for rel, text in sorted(markdown.items()):
        source = root / rel
        for skill in SKILL_ROUTE.findall(text):
            target = f"skills/{skill}/SKILL.md"
            if target in markdown:
                graph[rel].add(target)
            else:
                errors.add((rel, "first-hop", f"focused skill route is absent: {target}"))
        for raw in LINK.findall(text) + BACKTICK_PATH.findall(text):
            path = resolve_target(root, source, raw)
            if path is None:
                continue
            target = shown(root, path.resolve())
            if not path.exists():
                errors.add((rel, "first-hop", f"local reference does not resolve: {raw}"))
            elif target.endswith(".md"):
                graph[rel].add(target)
    return graph


def reaches(graph: dict[str, set[str]], start: str, target: str) -> bool:
    queue, seen = deque([start]), {start}
    while queue:
        node = queue.popleft()
        if node == target:
            return True
        for neighbor in graph.get(node, set()) - seen:
            seen.add(neighbor)
            queue.append(neighbor)
    return False


def validate_routes(
    graph: dict[str, set[str]], errors: set[tuple[str, str, str]]
) -> None:
    routes = (
        ("skills/workflow/SKILL.md", "skills/worker/SKILL.md", "worker"),
        ("skills/workflow/SKILL.md", "skills/review/SKILL.md", "review"),
        ("skills/workflow/SKILL.md", "skills/sprawl-review/SKILL.md", "sprawl"),
        ("skills/workflow/SKILL.md", "skills/git-commits/SKILL.md", "commit"),
        ("skills/workflow/SKILL.md", "skills/workflow/references/handoff-contracts.md", "handoff"),
        ("skills/workflow/SKILL.md", "skills/versioning/SKILL.md", "release"),
        ("skills/workflow/references/handoff-contracts.md", "skills/worker/SKILL.md", "worker handoff"),
        ("skills/workflow/references/review-rubrics.md", "skills/review/SKILL.md", "review rubric"),
        ("skills/instruction-review/SKILL.md", "skills/review/SKILL.md", "instruction review"),
        ("skills/coordination/SKILL.md", "skills/workflow/references/handoff-contracts.md", "coordination handoff"),
    )
    for start, owner, label in routes:
        if not reaches(graph, start, owner):
            errors.add((start, "owner-route", f"{label} route does not reach {owner}"))


def validate_text(
    root: Path, markdown: dict[str, str], errors: set[tuple[str, str, str]]
) -> None:
    for path, text in sorted(markdown.items()):
        for label, expression in RUNTIME:
            if match := re.search(expression, text, re.I | re.S):
                errors.add((path, "runtime-neutral", f"prohibited {label}: {match.group(0)!r}"))
        for expression in MUTABLE_STATE:
            if match := re.search(expression, text, re.I):
                errors.add((path, "projection-state", f"prohibited mutable planning-state procedure: {match.group(0)!r}"))

    readme = (root / "README.md").read_text(encoding="utf-8")
    readme_links = set(LINK.findall(readme))
    for target in (
        "docs/coordination-model.md", "docs/storage-and-history.md",
        "docs/mcp-reference.md", "docs/dashboard-and-launcher.md",
    ):
        if target not in readme_links or not (root / target).is_file():
            errors.add(("README.md", "readme-link", f"missing focused link {target}"))

    coordination = markdown.get("skills/coordination/SKILL.md", "")
    workflow = markdown.get("skills/workflow/SKILL.md", "")
    preserved = (
        ("skills/coordination/SKILL.md", coordination, r"Workspace\s*->\s*Project\s*->\s*Initiative\s*->\s*Sequence\s*->\s*Cycle\s*->\s*Task", "canonical hierarchy"),
        ("skills/coordination/SKILL.md", coordination, r"Every initiative has at least one sequence", "mandatory sequence"),
        ("skills/workflow/SKILL.md", workflow, r"(?:require.{0,80}coordination plane|coordination is mandatory)", "mandatory coordination"),
        ("skills/workflow/SKILL.md", workflow, r"fresh.{0,120}surgeist-holistic-reviewer|surgeist-task-reviewer.{0,80}fresh.{0,80}surgeist-holistic-reviewer", "fresh task and holistic reviews"),
        ("skills/workflow/SKILL.md", workflow, r"\$surgeist-agent:sprawl-review", "initiative sprawl review"),
        ("skills/workflow/SKILL.md", workflow, r"Cargo.{0,140}\$surgeist-agent:versioning|\$surgeist-agent:versioning.{0,140}Cargo", "Cargo-led initiative versioning"),
        ("skills/workflow/SKILL.md", workflow, r"publish(?:ed|es|ation)?.{0,220}remote.{0,30}main", "reviewed publication and readback"),
        ("skills/workflow/SKILL.md", workflow, r"Never.{0,80}(?:`unsafe`|executable unsafe)", "absolute unsafe prohibition"),
        ("skills/workflow/SKILL.md", workflow, r"(?:no|never|without).{0,40}generic.{0,20}(?:fallback|profile)", "no generic profile fallback"),
    )
    for path, text, expression, label in preserved:
        if not re.search(expression, text, re.I | re.S):
            errors.add((path, "preserved-decision", f"missing preserved {label}"))

    catalog = re.compile(
        r"(?im)^#{1,6}\s+(?:complete\s+)?mcp\s+(?:tool|field)\s+catalog\b|"
        r"^\|\s*tool\s*\|\s*request fields?\s*\|\s*response fields?\s*\|"
    )
    for path in sorted(root.rglob("*.md")):
        rel = shown(root, path)
        if rel != "docs/mcp-reference.md" and not rel.startswith("plans/"):
            if catalog.search(path.read_text(encoding="utf-8")):
                errors.add((rel, "mcp-catalog", "complete MCP field catalogs belong only in docs/mcp-reference.md or source"))


def main(argv: list[str]) -> int:
    if len(argv) > 2:
        print("usage: validate_instruction_system.py [repository-root]", file=sys.stderr)
        return 2
    root = Path(argv[1] if len(argv) == 2 else ".").resolve()
    errors: set[tuple[str, str, str]] = set()
    if not root.is_dir():
        errors.add((str(root), "root", "repository root is not a directory"))
    else:
        markdown = {
            shown(root, path): path.read_text(encoding="utf-8")
            for path in sorted((root / "skills").rglob("*.md"))
        }
        validate_skills(root, markdown, errors)
        validate_profiles(root, errors)
        validate_contracts(markdown, errors)
        graph = build_graph(root, markdown, errors)
        validate_routes(graph, errors)
        validate_text(root, markdown, errors)
    if errors:
        for path, code, message in sorted(errors):
            print(f"ERROR {code} {path}: {message}")
        return 1
    print("instruction system validation passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
