# One Of Each In A Sentence

This rule applies to all prose output: replies, issues, pull requests, commit
messages, documentation, skills and comments. It adds to ASD-STE100
(`pisct:asd-ste100`). Apply both to each text. STE requires one instruction in
each sentence and one meaning for each word. This rule extends that requirement
to every structure that a reader must resolve.

## The Rule

Each sentence holds one of each structure. If a sentence holds two of the same
structure, rewrite the sentence or split it.

## Doubled Structures

| Structure | Example of a double | Rewrite |
| --- | --- | --- |
| Negatives and restrictions: `no`, `not`, `never`, `only`, `alone`, `without`, `cannot`, `unless` | "The reviewer found no sentence that STE could not express without a change of meaning." | "STE can express every sentence and keep its meaning." |
| Two restrictions on one thing | "Run the integration tests only for what only those tests cover." | "The test guide lists the cases that need the integration tests. Run those tests only for these cases." |
| A restriction across two sentences | "Some cases are covered by the integration tests alone. Run the integration tests only for these cases." | Put the first restriction as a positive fact: "The test guide lists the cases that need the integration tests." |
| Two actions in one instruction | "Show and check a change in a browser." | "Show a change in a browser. Check the change in the same browser." |
| A list of exclusions | "The parser has no network access, no file access and no global state." | "The parser is independent of the network, of the file system and of global state." |
| A noun repeated in one sentence | "While two versions are compared on the history page, show the changes as cards on the history page." | "While two versions are compared on the history page, show the changes there as cards." |
| A noun repeated across adjacent sentences | "are copies of … are copies of … describes these copies" | "come from a component kit … come from a charting package. Both are copied as source." |
| A word repeated with one role | "continues to run the old script and to use the old styles" | "keeps the old script and styles" |
| A restriction and a redundant modifier | "Components only use values that are already prepared." | "Components use prepared values only." |
| One rule said twice | "Put the retry in the client. Use the client in `fetch_page`." | "Put the retry in the client. This client is in `fetch_page`." |
| One word with two senses in one passage | "Use a debugger first … Use this skill for all work under `src/`." | "Start with a debugger … Use this skill for all work under `src/`." |

## Structures That Are Not Doubles

- A list of parallel items with one role: "a button, a menu, a tooltip or an
  icon".
- Alternatives in one condition: "only when the user names it or chooses a
  version".
- Two parallel facts with one verb each: "Code uses a monospace font, and all
  other text uses a sans-serif font."
- Two actions that occur at the same time, as STE allows: "Open the valve and
  listen for air flow."
- A technical name that contains a repeated word or a negative, such as
  `font-variant-ligatures: none` or `--no-verify`. Technical names stay
  exactly as written.

## Procedure To Check A Text

1. Find each sentence with two or more of `no`, `not`, `never`, `only`,
   `alone`, `without`, `cannot` or `unless`.
2. Rewrite the sentence as a positive statement. If a positive statement
   changes the meaning, split the sentence. Put one restriction in each
   sentence.
3. Find each instruction with two verbs. If the two actions occur one after
   the other, make one sentence for each verb.
4. Find each noun that occurs two times in one sentence or in two adjacent
   sentences. Replace the second occurrence with "there", "it", "both" or a
   plain reference, if the referent stays clear.
5. Find each rule that occurs two times, as a positive and as a negative.
   Keep the form that states the rule completely.
6. Compare the result with the old text, rule by rule. The scope, the
   conditions, the exceptions and the owner of each rule stay the same.

## Priority

The meaning of a rule has priority over this style. If a rewrite changes the
meaning, keep the meaning and report the sentence.
