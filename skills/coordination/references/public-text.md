# Public Text

Use for text other people read: commit messages, pull request titles and
bodies, issue bodies and comments, label descriptions, and tracked files,
including documentation, code comments, test names, and identifiers. A
repository's guide and checks may add rules, such as banned words.

- Describe the product and the change. Never describe the repository's owner,
  their work, their data, their files, or their machine; use made-up examples
  or the repository's own samples. A public host keeps every earlier revision of
  an issue or pull request body, so check the text before it is first posted.
- Do not attribute the work to a development tool, agent, or model, and add no
  "Generated with" line or tool co-author trailer. Name no local path, such as a
  scratch folder or worktree; describe evidence by its content.
- Write each sentence under [one of each in a sentence](one-of-each.md).
- State the current fact concisely, with no emphasis words; delete one rather
  than replacing it with a synonym.
- A tracked file describes the product as it is. It gives no account of the
  product's history or plans. A commit message or pull request body may explain
  what changed and why.
- Record provenance as the repository records it for comparable work:
  incorporated third-party code gets its origin records, and original work gets
  no statement about what it was not derived from.
- Cite a commit by hash only once it is on the default branch, because a rebase
  replaces a branch commit; name an unlanded commit by its branch and subject,
  and describe a measurement by its method and inputs.
