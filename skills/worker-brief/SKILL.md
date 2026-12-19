---
name: worker-brief
description: Write the brief for a subagent or another session - implementation, review, evaluation, diagnosis, or investigation - from the current skill and guide text, not from memory. Use every time before launching an agent or giving one a new assignment, including a follow-up that changes its scope.
---

# Worker Brief

A brief is the worker's whole view of the assignment, and the worker follows it
as written. A brief written from memory of a skill passes the coordinator's
drift on as instructions. Write each brief from the current source.

## Read The Sources First

Before drafting, read the current text of the repository guide and of each skill
the assignment will use, even when you read them earlier in this session. Over a
long session recollection drifts from the files; a skill read hours ago is not
current. Read the sections the assignment relies on.

## Write The Brief

Give the worker what only you know:

- the objective and the expected result;
- exact scope: repositories, paths, branch, revision or commit range, and what
  is out of scope;
- acceptance criteria, stated as observable outcomes;
- authority: what the worker may change, run, commit, push, or publish, what it
  must leave alone, and, when others work in the same checkout, that it shares
  the workspace and must preserve their edits;
- explicit user constraints, marked as the user's and quoted where wording
  matters;
- any method you chose that no source sets, such as an order of work or a
  command, marked as your choice and revisable against the sources;
- available evidence, and what it does and does not establish;
- what to return.

Start each brief from the sources and the current assignment, not from an
earlier brief. Do not repeat history the worker already holds and that is still
current.

For method, name the skills and guide sections the worker must read, and tell it
to read them itself. Do not restate, paraphrase, summarize, or adapt a skill or
guide rule in the brief. When the assignment needs a rule that neither a skill
nor the guide states, write it as a task-specific constraint and say whose
decision it is.

For an independent review, give the requirements, the exact artifacts or range,
the evidence, including the implementer's commands and results, and the matching
review skill. Leave any rerun to the reviewer's judgment under `pisct:testing`,
and do not supply the author's conclusion or an expected verdict.

## Route Lessons To Their Owners

A lesson from a review or a failed attempt is not a brief section. Route it to
the source that owns it: a repository rule to the guide, a method rule to its
skill, a task decision to the owning issue, each under the authority that
change needs. Until its owner holds it, state the lesson once, as a task-specific constraint
in the brief for the task that needs it, check it against the sources like any
other instruction, and stop stating it once the owner holds it. Never carry a list of lessons from brief to brief.

## Check Before Sending

Compare every instruction in the draft with the text you just read. Remove any
sentence that restates a skill or the guide. Where the draft conflicts with a
skill or the guide, the source wins unless the user directed otherwise for this
task; then mark the instruction as the user's constraint. Send the brief only
when nothing in it contradicts the sources it names.
