# Site design notes

The site at https://aicommit.suenot.com. This file records the design tokens and why the copy reads the way it does, so later changes can be checked against it.

## Subject and job

aicommit is a command-line tool: it reads the staged git diff and writes the commit message. Readers are developers who live in a terminal and in git. The home page has one job: show what the tool prints for a real diff, then show how to install it and point it at a model. The docs pages have to stay readable for long technical text.

## Identity

- **Mark:** the letters "ai" set as one ligature; the dot of the i is an amber spark. It reads as the start of the command name and as the small thing that happens before a commit. Files: `public/logo.svg`, `public/favicon.svg`, `src/components/Mark.astro`; rendered PNGs in `public/` and `public/brand/`.
- **Type:** Commit Mono for headings, the brand name and code (a terminal tool; the headline is set like a command line). Atkinson Hyperlegible Next for body text (long docs pages). Two families, clearly different jobs.
- **Colour:** cool paper and ink like a terminal in daylight; the only accent is amber, used for the spark, the commit message highlight in the demo and focus. Diff green and red are used only for diffs.

| Token | Light | Dark |
|---|---|---|
| paper (background) | #f2f4f7 | #101822 |
| panel | #e7ebf0 | #18222f |
| ink (text) | #17202c | #e3e8ef |
| muted | #546072 | #9aa6b7 |
| rule | #d2d9e2 | #283548 |
| amber (text accent) | #8a5800 | #f0b44a |
| spark | #e39b12 | #f0b44a |
| add (text / background) | #12673f / #d8ecdf | #7ad7a4 / #15301f |
| del (text / background) | #a3241c / #f5ddd9 | #ff9e94 / #3a1d21 |

- **Layout:** left-aligned, one column of text up to about 70 characters; the home hero puts the headline next to a terminal window that replays one real run (diff, command, generated message, token count). The demo types the message once when it scrolls into view, respects reduced motion and has a "Run again" button.
- **Docs:** sticky sidebar grouped by topic (folds into "All pages" under 960 px), prev/next links, "Edit on GitHub", "Section sources" lists folded into "Source files", links to source files go to GitHub, Mermaid diagrams drawn in the site colours.

## Copy record

### Meanings considered

1. It writes the commit message from the staged diff: the core, kept.
2. You choose where the diff goes: free OpenRouter models, Ollama on your own machine, any OpenAI-compatible API, Claude Code or OpenCode: kept (privacy and cost are the first questions).
3. The message follows the team's rules: Conventional Commits, commitlint, language, length: kept.
4. You stay in control: review and edit before committing, or let it run (hook, watch mode): kept.
5. It also works in VS Code and in CI: kept, lower on the page.
6. Speed, "AI-powered", star counts, model names as a selling point: dropped, they do not help a reader decide.

### Headline variants

1. **Commit messages written from your staged diff** (chosen)
2. Stop writing commit messages
3. git add, then aicommit
4. Your diff, described
5. The commit message, written from the change itself
6. Let the diff write the commit message
7. Conventional Commits from what you staged
8. A commit message for every staged change
9. From staged diff to commit in one command
10. Commit messages that say what changed
11. AI commit messages in your terminal
12. Describe the change, not the chore

Why 1 won: it names the input (the staged diff) and the output (a commit message) in plain words, with no promise the tool cannot keep. It matches the demo right next to it, and set in Commit Mono it reads like a terminal line. 2 and 6 are clever but say nothing about how; 3 needs the reader to know the tool already; 7 narrows it to one convention; 11 leads with "AI", which is the least useful word for this reader.

### Lede variants

1. Run aicommit after `git add`. It turns the staged diff into a short Conventional Commits message and commits it. Use free OpenRouter models, Ollama on your own machine, any OpenAI-compatible API, Claude Code or OpenCode. (chosen: says when to run it, what happens and where the diff goes)
2. aicommit reads what you staged and writes the message for you, with the model you pick. (shorter, but hides that it commits)
3. One command after git add: a commit with a message that says what changed. Free models, local models or your own API. (rhythm is good, "says what changed" is a claim)

### Section headings

Install / Set up a repository / Choose where your diff goes / Written the way your team commits / Review it, or let it run / In your editor and CI. Each one says what the reader gets from the section; numbered markers are used only for "Set up a repository", which is a real sequence.
