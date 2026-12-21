# One Of Each In A Sentence

This rule applies to all prose output: replies, issues, pull requests, commit
messages, documentation, skills and comments. It adds to ASD-STE100
(`pisct:asd-ste100`). STE requires one instruction in each sentence and one
meaning for each word. This rule extends that requirement to every structure
that a reader must resolve.

## The Rule

Each sentence holds one of each structure. If a sentence holds two of the same
structure, rewrite the sentence or split it.

## Doubled Structures

| Structure | Example of a double | Rewrite |
| --- | --- | --- |
| Negatives and restrictions: `no`, `not`, `never`, `only`, `alone`, `without`, `cannot`, `unless` | "The reviewer found no sentence that STE could not express without a change of meaning." | "STE can express every sentence and keep its meaning." |
| Two restrictions on one thing | "Open the application window only for what only the window has." | "The how-to lists the items that need the application window. Open the window only for these items." |
| A restriction across two sentences | "Some items are in the application window alone. Open the application window only for these items." | Put the first restriction as a positive fact: "The how-to lists the items that need the application window." |
| Two actions in one instruction | "Show and check a change in a browser." | "Show a change in a browser. Check the change in the same browser." |
| A list of exclusions | "It has no React, no code from the packages of the view and no host command." | "It is independent of React, of the packages of the view and of the host commands." |
| A noun repeated in one sentence | "While versions are compared on the Pieces page, show A as cards on the Pieces page." | "While versions are compared on the Pieces page, show A there as cards." |
| A noun repeated across adjacent sentences | "are copies of … are copies of … describes these copies" | "come from shadcn/ui … come from React Flow UI. Both are copied as source." |
| A word repeated with one role | "continues to run the old script and to use the old styles" | "keeps the old script and styles" |
| A restriction and a redundant modifier | "Components only use values that are already prepared." | "Components use prepared values only." |
| One rule said twice | "Place it with the middleware. Use the middleware in `Popover`." | "Place it with the middleware. This middleware is in `Popover`." |
| One word with two senses in one passage | "Use a browser first … Use for all work under ui/." | "Work in a browser first … Use for all work under ui/." |

## Structures That Are Not Doubles

- A list of parallel items with one role: "a popover, a dropdown, a tooltip or
  an arrow".
- Alternatives in one condition: "only when the user names it or chooses a
  version".
- Two parallel facts with one verb each: "Mono text uses JetBrains Mono, and
  all other text uses Inter."
- A technical name that contains a repeated word or a negative, such as
  `font-variant-ligatures: none` or `null_on_oob`. Technical names stay
  exactly as written.

## Procedure To Check A Text

1. Find each sentence with two or more of `no`, `not`, `never`, `only`,
   `alone`, `without`, `cannot` or `unless`.
2. Rewrite the sentence as a positive statement. If a positive statement
   changes the meaning, split the sentence. Put one restriction in each
   sentence.
3. Find each instruction with two verbs. Make one sentence for each verb.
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
