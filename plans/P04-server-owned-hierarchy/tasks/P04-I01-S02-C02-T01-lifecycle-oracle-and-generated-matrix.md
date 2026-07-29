# P04/I01/S02/C02/T01 Lifecycle Oracle And Generated Matrix

## 01. Outcome

Implement an independent test-owned lifecycle oracle and use it with canonical,
negative, pairwise, and deterministic generated scenarios to prove complete
action ordering.

## 02. Dependency

Clean holistic acceptance of `P04/I01/S02/C01`.

## 03. RED Evidence

Add canonical failures for the two-task cascade, completed-but-unreviewed
dependency release, stale envelopes, illegal adjacent transitions, missing
dependency shapes, correction loops, and generated server/oracle divergence.

## 04. Work

Own new test-only model and generator modules, lifecycle/dependency scenario
files, coverage links, and replacement of equivalent imperative cases after
parity.

The oracle models only public project stage, planning generation, action role,
kind, path, generation and state, dependencies, accepted implementation/review
state, reservations, invalidation, next eligibility, and cursor changes. It
imports no production lifecycle types or logic. Use deterministic seeds and a
test-owned failing-prefix minimizer without adding a dependency.

## 05. Acceptance

1. Initial project authoring begins only after server-owned create and start.
2. Every legal and illegal adjacent lifecycle transition has explicit evidence.
3. Every implementation receives immediate task review.
4. Completed but unaccepted dependencies cannot unlock dependents.
5. No-dependency, chains, fan-in, fan-out, independent branches, add/remove,
   duplicate, self, cycle, unknown, ordering, and restart cases are covered.
6. Worker/reviewer return, correction, stale generation/context, holistic
   closure, sprawl, SemVer, generation, publication, and completion are covered.
7. Generated sequences compare predictions and public readback, print seeds,
   and minimize failing prefixes.
8. Canonical examples remain readable and also test the oracle.

## 06. Evidence

Run oracle unit tests, canonical and negative lifecycle cases, bounded generated
seeds, coverage meta-tests, fast conformance, and accepted Rust gates.

## 07. Commit

Commit only the independent oracle, generator, lifecycle/dependency scenarios,
parity migrations, and evidence.
