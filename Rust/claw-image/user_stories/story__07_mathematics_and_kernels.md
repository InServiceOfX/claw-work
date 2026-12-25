# 07 — Read the mathematics next to the kernels

As a mathematician, I want one document that defines each map of the model and says
which kernel computes it, so that I can check the code against the formula.

## Acceptance

- Spaces, index sets and maps are defined before use.
- Each kernel in the library appears in a table with its formula, its file and the
  test that checks it.
- Exact statements (block-causal attention and the prefix cache, strip convolution,
  merging partial softmax results) come with proofs; rounding claims are stated as
  measurements or bounds.
- The document compiles with `pdflatex` without errors.

<!-- pdd-story-prompts: ["prompts/document_latex.prompt"] -->
