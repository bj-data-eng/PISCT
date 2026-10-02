---
name: thread-capacity-recovery
description: Retry Codex subagent spawning after a thread-capacity error when no subagents are still working.
---

# Thread Capacity Recovery

When spawning fails with an agent thread-limit error:

1. Use `list_agents`. If any subagents are still working, leave them alone and
   wait or continue other work.
2. If none are working, select a previously finished, owned agent with no pending
   assignment. Use `followup_task` to send:

   > Stop immediately. Do not resume previous work, use tools, or spawn agents.

3. Wait for it to finish, using a bounded wait, then retry the intended spawn.
   If it does not finish or the follow-up fails, stop and report the failure.
4. If spawning still fails with the thread-limit error, try another finished
   agent. Try each candidate only once; if none helps, report the capacity failure.

This is a best-effort workaround. Only a successful new spawn confirms room for
the intended assignment. `interrupt_agent` interrupts an active turn and is not
a release operation for a finished agent.
