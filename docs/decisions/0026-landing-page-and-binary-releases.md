# 0026. Landing page and binary releases

- Status: accepted (not implemented yet)
- Date: 2026-12-31

## Context

Opening `inflexible.dev` today lands straight in the playground. A person who wants to judge the
idea (not yet to learn the language) sees an editor and no explanation of what the language is
for, how it differs from others, or what state it is in. There is also no way to run programs
locally except building from source: the `inflexible` binary (`run`, `test`, `check`, `fmt`)
exists, but nothing publishes it.

The site is served by Firebase Hosting from `playground/dist` and deployed by
`.github/workflows/deploy-playground.yml` on every push to `main` (see `docs/DEPLOY.md`).

## Decision

### Site

- **`inflexible.dev/` is a landing page; the playground moves to `inflexible.dev/playground/`.**
  Both are built by the same workflow and published in the same Firebase deploy.
  `firebase.json` serves a `public/` folder that holds the landing page at its root and the
  playground build under `playground/`. Vite is configured with `base: '/playground/'`.
- **Old links keep working.** Anything the playground accepted at the root (an example selected by
  query string or hash) is redirected by a rule in `firebase.json` or by the landing page to the
  same address under `/playground/`.
- **Plain static HTML and CSS, no framework and no new npm dependency.** It is one page. If the
  site later gets documentation or a blog, a static generator (Astro) is considered then, in its
  own decision.
- **The audience is a person judging the idea.** The page is written for a developer who has a
  few minutes, in this order:
  1. the mark, one sentence ("Only one way to do each thing"), and two buttons: "Try it in the
     browser" and "GitHub";
  2. a real program next to its output; if cheap, a small embedded editor that runs it;
  3. three or four ideas, each with a short example: one way (canonical formatting checked by the
     compiler, no `if` or loops), immutable and statically typed, errors as values, runs in the
     browser;
  4. a "same task, many ways in other languages, one way here" comparison;
  5. links to Examples, Exercises (when they exist), the SPEC, the decisions and the roadmap;
  6. an honest status: experimental, what works today and what is planned;
  7. a footer with GitHub and the license.
- **Same look as the playground**: the green mark with the white x, the same colors and a
  monospace font for code, light and dark.
- **Sharing**: title, description and Open Graph and Twitter tags using
  `docs/images/social-preview.png`; `sitemap.xml` and `robots.txt`.

### Binary releases

- **Binaries are published as GitHub Releases**, not by Firebase. A workflow
  `.github/workflows/release.yml` runs when a tag `vX.Y.Z` is pushed. It builds the `inflexible`
  binary for macOS (Apple Silicon and Intel), Linux (x64 and arm64) and Windows (x64), packs each
  one (`.tar.gz`, `.zip` on Windows), writes a `SHA256SUMS` file and attaches everything to the
  release. The release runs the same fmt, clippy and test steps first.
- **Versioning**: the first release is `0.1.0` and says it is experimental. `inflexible
  --version` prints the workspace version. The tag must match the version in `Cargo.toml`, and
  the workflow fails if it does not.
- **One-line install**: `install.sh`, served from `inflexible.dev/install.sh`, detects the
  system and architecture, downloads the matching archive from the latest release, checks its
  checksum and puts the binary in `~/.local/bin` (or the directory given by an environment
  variable), telling the person if it is not on the `PATH`. It never uses `sudo`.
- **On the landing page**: a "Download" button that picks the person's system with a few lines
  of JavaScript and links to the release asset, a "Other platforms" link to the releases page,
  and the install command beside it. Also mentioned: `cargo install --git
  https://github.com/gustavodomenico/inflexible inflexible-cli` for people with Rust.
- **No signing at first.** macOS Gatekeeper and Windows SmartScreen warn about unsigned
  binaries downloaded by a browser. The `curl` install is not affected on macOS (no quarantine
  mark). The page says this in one sentence. Signing and notarization wait until there is a
  reason to pay for them.
- **Out of scope for now**: Homebrew, Scoop, a Docker image, auto-update.
- **Publishing needs a tag push.** Creating a release is an explicit step by the maintainer; no
  release is made by a normal push to `main`.

## Alternatives considered

- **Keep the playground at the root with a banner**: the first screen would still be an editor
  without context. Rejected.
- **A framework (Astro, Next.js) from the start**: more tooling and dependencies for a single
  page. Rejected for now; easy to adopt later since the page is static.
- **Hosting binaries on Firebase**: no versioning, no release notes, and the size would be
  served from the site. GitHub Releases gives stable per-version URLs for free.
- **Publishing on every push to `main` (a "nightly")**: many releases with no meaning for a
  person judging the idea. A tag marks a deliberate version.
- **Only `cargo install`**: needs a Rust toolchain, which is exactly what a person evaluating
  the language may not have.
- **A hosted "run" server instead of a download**: the playground already runs in the browser.

## Consequences

- `firebase.json`, the deploy workflow and `docs/DEPLOY.md` change: a `public/` folder is
  assembled from the landing page and the playground build; the playground URL changes to
  `/playground/`, which affects the README, the social preview text and every link to the site.
- The playground build needs the new base path, and its links to examples and exercises are
  checked.
- A release workflow and `install.sh` are new files that must be tested on the three systems; the
  script is checked with `shellcheck` in CI.
- `docs/DEPLOY.md` gains a section on cutting a release (tag, workflow, checking the assets).
- Every release exposes the CLI to people who are not the maintainer, so the `--version` output,
  `--help` and the error messages of `run` and `check` become part of the first impression.
