# AGENTS.md

This repository is maintained with AI assistance.

## Read first

- [`EDITORIAL.md`](EDITORIAL.md) — editorial, brand and publication policy.
- [`README.md`](README.md) — project overview and setup.

## Working style

- Always use the ask-user/question tool when there is anything to decide or
  confirm, with a short option list (recommended first) instead of choosing
  silently or writing the question as plain text. That covers which roadmap
  item to do next, scope, dates, whether to publish or merge, ambiguous
  requests ("próximos itens", "tente de novo", "use ask user"), and the end of
  every turn that leaves a decision pending. If the tool is not available, ask
  in plain text as a last resort.
- How to ask correctly: invoke the `question` tool with a `questions` array
  (each entry has `question`, a short `header`, and `options` as
  `{label, description}` pairs, recommended option first). Never emit the
  question as prose or as pseudo tool-call markup such as `<question>` or
  `<invoke name="question">` - that is text, not a tool call, and the user sees
  no prompt.

  Correct: a real tool call, for example

  ```
  question({ questions: [{ header: "Next step",
                            question: "Which item should I do next?",
                            options: [{ label: "Docs (Recommended)", description: "..." },
                                      { label: "Nothing now", description: "..." }] }] })
  ```

  Wrong (renders as text and nobody can answer):

  ```
  <question>
  <option label="Docs">...</option>
  </question>
  ```

<!-- paneb-editorial:begin -->
## Editorial, brand and publications

The public narrative of this project is owned by [`paneb-editorial`](https://github.com/thepaneb/paneb-editorial). See [`EDITORIAL.md`](EDITORIAL.md) for the approved positioning, canonical links and the stop rule.

Do not create or edit landing pages, social posts, press kits, OG images or publication automation here. Technical docs and code remain owned by this project.
<!-- paneb-editorial:end -->
