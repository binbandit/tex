# Tex workflow

- Use subagents for independent work or review. Run them in a fresh Rex tab with explicit session and pane targets. Assign file ownership before parallel edits.
- Keep changes small and focused. Use `kt` for each logical save, then review and land with `kt land --granularity fine`. Keep tests with the behavior they cover.
