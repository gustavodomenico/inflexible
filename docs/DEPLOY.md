# Deploying the site and cutting a release

How the code gets from a local checkout to **https://inflexible.dev** (the landing page and the
playground), how a binary release is made, the one-time setup that made the site work, and what to
do when something goes wrong.

## Overview

```
local checkout ──git push──▶ GitHub (main) ──▶ GitHub Actions ──▶ Firebase Hosting ──▶ inflexible.dev
                                               test + build       static files        DNS at GoDaddy
```

- The site is **static**. The landing page is plain HTML and CSS (`site/`). The playground's
  front end and interpreter are compiled to WebAssembly and run in the browser, in a Web Worker,
  so there is no server to deploy, only files. `scripts/build-site.sh` assembles them into
  `public/` (git-ignored):

  ```
  public/index.html, style.css, download.js     the landing page (inflexible.dev/)
  public/install.sh                              the one-line installer (inflexible.dev/install.sh)
  public/robots.txt, sitemap.xml, social-preview.png, favicon.svg, apple-touch-icon.png
  public/playground/                             the playground build (inflexible.dev/playground/)
  ```

  Vite builds the playground with `base: '/playground/'`, so every asset URL (JavaScript,
  WebAssembly, worker, favicon) starts with `/playground/`.
- **Every push to `main`** runs `.github/workflows/deploy-playground.yml` ("Deploy site"). It
  tests the workspace, builds the site and publishes `public/` to Firebase Hosting. If any step
  fails, nothing is published and the site keeps the previous version.
- **Binary releases are separate**: they are made by `.github/workflows/release.yml` when a tag
  `vX.Y.Z` is pushed, and live on GitHub Releases, not on Firebase (see
  [Cutting a release](#cutting-a-release)).
- Firebase Hosting serves the files from Google's CDN with a free, automatically renewed
  HTTPS certificate. It also answers on the project's default address,
  https://project-1a10fe9c-31e3-41b7-bfa.web.app.
- The domain `inflexible.dev` is registered at GoDaddy. Its DNS records point to Firebase
  Hosting.

## Day to day

Publishing is pushing:

```sh
git push origin main
```

The run appears under the repository's **Actions** tab ("Deploy playground") and takes a few
minutes. A newer push cancels a run that has not finished (`concurrency` in the workflow). A
run can also be started by hand from the Actions tab (**Run workflow**, thanks to
`workflow_dispatch`).

### What the workflow does

| Step | Why |
|---|---|
| Check that the lockfile uses the public npm registry | Fails in seconds if `playground/package-lock.json` has URLs the runner cannot reach (see [Troubleshooting](#troubleshooting)) |
| Rust toolchain with the `wasm32-unknown-unknown` target, cache, `wasm-bindgen` 0.2.131 | `wasm-bindgen` must match the crate version in `Cargo.lock` |
| `shellcheck` on `site/install.sh` and `scripts/build-site.sh` | Shell scripts that people run on their machines must be clean (shellcheck is preinstalled on `ubuntu-latest`) |
| `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test` | Nothing is published unless the workspace is clean and every test passes |
| `npm ci` in `playground/` | Installs exactly what the lockfile says |
| `scripts/build-site.sh` | `npm run build` in `playground/` (WebAssembly module, type check, bundle into `playground/dist`), then assembles `public/` |
| `FirebaseExtended/action-hosting-deploy@v0` | Uploads `public/` to the `live` channel of the Firebase project |

### The files involved

| File | Content |
|---|---|
| `.github/workflows/deploy-playground.yml` | the workflow above |
| `.github/workflows/release.yml` | the release workflow (see [Cutting a release](#cutting-a-release)) |
| `scripts/build-site.sh` | assembles `public/` from `site/` and the playground build |
| `site/` | the landing page (`index.html`, `style.css`, `download.js`), `install.sh`, `robots.txt`, `sitemap.xml` |
| `firebase.json` | what Firebase Hosting serves: `public/`, with long-lived caching for `/playground/assets/**` (file names there contain a content hash, so a new build gets new names) and `install.sh` served as `text/plain` |
| `.firebaserc` | the Firebase project the CLI uses by default: `project-1a10fe9c-31e3-41b7-bfa` |
| GitHub secret `FIREBASE_SERVICE_ACCOUNT` | the JSON key the workflow deploys with. It lives only in GitHub, never in the repository |

## Cutting a release

A release is a GitHub Release with one archive per system and a `SHA256SUMS` file. It is made
only by pushing a tag; a normal push to `main` never makes one. The first release is `0.1.0` and
is marked experimental.

### Steps

1. Pick the version `X.Y.Z` and set it in `Cargo.toml`, under `[workspace.package]`
   (`version = "X.Y.Z"`). Every crate uses it, and `inflexible --version` prints it.
2. Run `cargo build --workspace` so that `Cargo.lock` is updated (the workflow builds with
   `--locked`, so a stale lockfile fails it), then `cargo test --workspace`.
3. Commit the change (`Cargo.toml` and `Cargo.lock`) and get it into `main`.
4. Tag that commit and push the tag:

   ```sh
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```

   The tag must be exactly `v` plus the version in `Cargo.toml`.

### What the workflow does

`.github/workflows/release.yml`, in three stages:

| Job | What it does |
|---|---|
| `verify` | Fails if the tag is not `v<workspace version>`; then `cargo fmt --check`, `cargo clippy -D warnings` and `cargo test` |
| `build` (five in parallel) | `cargo build --release --locked -p inflexible-cli --target <target>` for `aarch64-apple-darwin` (macos-latest), `x86_64-apple-darwin` (cross-built on macos-latest), `x86_64-unknown-linux-gnu` (ubuntu-22.04), `aarch64-unknown-linux-gnu` (ubuntu-22.04-arm) and `x86_64-pc-windows-msvc` (windows-latest). Runs `inflexible --version` where the binary can run, packs `inflexible-<version>-<target>.tar.gz` (`.zip` on Windows) holding a folder of the same name with the `inflexible` binary, and uploads it as an artifact |
| `release` | The only job with `contents: write`. Collects the five archives, writes `SHA256SUMS`, and runs `gh release create vX.Y.Z` with the archives, the checksums and notes that say the release is experimental. A version with a `-` (for example `0.2.0-rc1`) is marked as a pre-release |

The Linux binaries are built on Ubuntu 22.04 so that they run on systems with glibc 2.35 or newer;
Alpine (musl) is not supported, and `install.sh` says so.

### Checking the result

1. **Actions** tab: all three jobs green. The run is named "Release vX.Y.Z".
2. **Releases** page: five archives and `SHA256SUMS`. Check one by hand:

   ```sh
   curl -fsSLO https://github.com/gustavodomenico/inflexible/releases/download/vX.Y.Z/SHA256SUMS
   curl -fsSLO https://github.com/gustavodomenico/inflexible/releases/download/vX.Y.Z/inflexible-X.Y.Z-aarch64-apple-darwin.tar.gz
   shasum -a 256 -c --ignore-missing SHA256SUMS      # sha256sum on Linux
   ```
3. **The installer**, from a clean shell and a throwaway folder:

   ```sh
   INFLEXIBLE_INSTALL_DIR=/tmp/ifx-check curl -fsSL https://inflexible.dev/install.sh | sh
   /tmp/ifx-check/inflexible --version      # inflexible X.Y.Z
   ```

   (`install.sh` is deployed with the site, so it is served after the next push to `main`.)
4. **The landing page**: the Download button reads the latest release from the GitHub API, so it
   shows "Download for <your system>" as soon as the release exists. Try it in a browser.
5. Smoke test a binary: `inflexible run examples/basics/helloWorld/main.ifx`.

### A bad release

- **Delete the release and the tag**, then fix and tag again (the same version if nobody used it,
  otherwise the next patch version):

  ```sh
  gh release delete vX.Y.Z --cleanup-tag --yes    # deletes the release and the remote tag
  git tag -d vX.Y.Z                                # the local tag
  ```

  Without `gh`: delete the release on the Releases page, then
  `git push origin :refs/tags/vX.Y.Z`.
- If the workflow failed before the `release` job, nothing was published: delete the tag as above,
  fix the cause and tag again. A tag that does not match `Cargo.toml` is the usual cause.
- `install.sh` and the landing page always use the latest release, so deleting the newest release
  makes them use the previous one by themselves.
- Signing: the binaries are not signed (decision 0026), so macOS and Windows may warn about a
  browser download. Only the `curl` install avoids the macOS warning.

## One-time setup (what was done, in order)

These steps are already done. They are written down so the setup can be understood, repeated
for another project, or repaired.

### 1. Firebase project

1. A Google Cloud project, "Inflexible" (`project-1a10fe9c-31e3-41b7-bfa`).
2. Firebase added to it in the [Firebase console](https://console.firebase.google.com/). The
   Firebase terms of service have to be accepted in the console first; until then the CLI
   fails with a 403 when adding Firebase to the project.
3. Hosting enabled. Its default site is `project-1a10fe9c-31e3-41b7-bfa`.

### 2. Hosting configuration in the repository

`firebase.json` and `.firebaserc` were written by hand. `firebase init hosting:github` expects
them and fails with "Didn't find a Hosting config" without them. `.gitignore` ignores the
Firebase CLI's local files (`.firebase/`, `firebase-debug.log*`).

### 3. Service account for GitHub Actions

The workflow authenticates as a service account, not as a person:

1. In Google Cloud, **IAM & Admin → Service Accounts**: create `github-deploy`
   (`github-deploy@project-1a10fe9c-31e3-41b7-bfa.iam.gserviceaccount.com`).
2. Grant it two roles:
   - **Firebase Hosting Admin**, to deploy;
   - **API Keys Viewer**, which the deploy action needs to read the project's configuration.
3. Create a **JSON key** for it (**Keys → Add key → JSON**).
   - The organization policy `iam.disableServiceAccountKeyCreation` blocks key creation by
     default. It was overridden **for this project only**, in **IAM & Admin → Organization
     policies**. If the managed variant `iam.managed.disableServiceAccountKeyCreation` is
     enforced, it needs the same override.
   - The "unified access policies" page is a different feature, and it requires billing. It is
     not the one to change.

### 4. The key as a GitHub secret

1. In the GitHub repository, **Settings → Secrets and variables → Actions → New repository
   secret**: name `FIREBASE_SERVICE_ACCOUNT`, value the whole content of the JSON key file.
2. **Delete the downloaded key file** from the local machine. GitHub keeps the only copy it
   needs, and a key on disk is a credential that can leak.

### 5. The workflow

`.github/workflows/deploy-playground.yml` was added and pushed to `main`, which ran the first
deploy. The site was then live at https://project-1a10fe9c-31e3-41b7-bfa.web.app.

### 6. The domain `inflexible.dev`

The domain was bought at GoDaddy. Connecting it:

1. **Firebase console → Hosting → Add custom domain → `inflexible.dev`**, without a redirect.
   Type the name by hand: a pasted value with a stray space fails with "enter a valid domain
   (not a URL)".
2. Firebase showed the records to add and the ones to remove. In **GoDaddy → My Products →
   Domains → inflexible.dev → DNS**:

   | Action | Type | Name | Value |
   |---|---|---|---|
   | edit (was `Parked`, i.e. GoDaddy's parking page, `3.33.130.190` and `15.197.148.33`) | A | `@` | `199.36.158.100` |
   | add | TXT | `@` | `hosting-site=project-1a10fe9c-31e3-41b7-bfa` |

   GoDaddy writes the domain itself as `@`; writing `inflexible.dev` in the name field would
   create `inflexible.dev.inflexible.dev`. Everything else stayed as it was:
   - the `NS` and `SOA` records, so the domain keeps GoDaddy's name servers;
   - the `_domainconnect` CNAME;
   - the `_dmarc` TXT, a mail policy on a different name, which does not conflict with the
     TXT on `@`.
3. **`www.inflexible.dev`**: added in Firebase as a second custom domain, **redirecting to
   `inflexible.dev`**. In GoDaddy, the existing `www` CNAME was changed from `inflexible.dev.`
   to `project-1a10fe9c-31e3-41b7-bfa.web.app`.
4. **Waiting.** The records propagated within minutes. Firebase's own check took a while
   longer to see them ("records not detected yet" meanwhile), then it issued the certificates
   by itself: no certificate is bought or configured. Until then, HTTPS on the domain fails,
   and `.dev` sites only work over HTTPS (the whole TLD is on browsers' HSTS preload list).

The result:

| Address | Answer |
|---|---|
| `https://inflexible.dev` | the landing page |
| `https://inflexible.dev/playground/` | the playground |
| `https://inflexible.dev/install.sh` | the installer script |
| `http://inflexible.dev` | 301 to `https://inflexible.dev/` |
| `https://www.inflexible.dev` | 301 to `https://inflexible.dev/` |
| `https://project-1a10fe9c-31e3-41b7-bfa.web.app` | the landing page (Firebase's default address, still served) |

### Old playground links

Before the landing page existed, the playground was the root of the site, so links such as
`https://inflexible.dev/?example=types/records` or `/?exercise=doubleIt` are out there. Firebase
redirects cannot match a query string, so the landing page handles them: a script in the `<head>`
of `site/index.html` sends a visit whose query has `example=` or `exercise=` to the same address
under `/playground/`, keeping the query and the hash. The cost is one load of the landing page's
HTML before the jump. `/playground` (no slash) is redirected to `/playground/` by Firebase itself.

## Operations

### Publish by hand

Only needed if GitHub Actions is down. It uses your own Firebase login instead of the service
account:

```sh
npm install -g firebase-tools   # once
firebase login                  # once
(cd playground && npm ci)
scripts/build-site.sh
firebase deploy --only hosting
```

### Roll back

**Firebase console → Hosting → Release history**: every deploy is kept. Choose an earlier
release and **Rollback**. The next push to `main` publishes again, so fix or revert the commit
too.

### Rotate the deploy key

1. Create a new JSON key for `github-deploy` (step 3; the policy override is still in place).
2. Replace the value of the `FIREBASE_SERVICE_ACCOUNT` secret in GitHub.
3. Re-run the latest "Deploy playground" run to confirm it works.
4. Delete the old key in **Service Accounts → github-deploy → Keys**, and delete the
   downloaded file.

### Check the DNS and the certificate

```sh
dig +short inflexible.dev A            # 199.36.158.100
dig +short inflexible.dev TXT          # "hosting-site=project-1a10fe9c-31e3-41b7-bfa"
dig +short www.inflexible.dev CNAME    # project-1a10fe9c-31e3-41b7-bfa.web.app.
curl -sI https://inflexible.dev | head -1
curl -sv https://inflexible.dev -o /dev/null 2>&1 | grep issuer
```

On a network with TLS inspection (a corporate proxy), `issuer` shows the proxy's certificate
authority instead of the real one. To see the real certificate, open the site from another
network, for example a phone on mobile data.

## Troubleshooting

| Symptom | Cause and fix |
|---|---|
| `npm ci` fails with `ENOTFOUND` on a private registry host, or the lockfile check fails | `playground/package-lock.json` was written behind a private npm registry (a company Artifactory), so its `resolved` URLs point there and the runner cannot reach them. Replace the registry prefix of those URLs with `https://registry.npmjs.org/`; the packages and their integrity hashes are the same. Your machine keeps using its configured registry, because npm swaps the default host for it. It happens again whenever a package is added or updated behind that registry, which is why the workflow checks it first |
| The run stays "queued" for a long time | GitHub Actions is degraded; see https://www.githubstatus.com. It starts by itself when GitHub recovers, or publish by hand |
| `wasm-bindgen` version mismatch | The `wasm-bindgen` crate in `Cargo.lock` changed; update the version in the workflow's `install-action` step (and the local `wasm-bindgen-cli`) to match |
| "Unknown service account" or a permission error in the deploy step | The secret holds a key for a deleted account or one without the roles of step 3. Check the account and its roles, then rotate the key |
| Key creation is refused ("service account key creation is disabled") | The organization policy of step 3 applies; override it for the project |
| Firebase says "records not detected yet" although `dig` shows them | Firebase checks on its own schedule; wait, or click **Verify** again later. Do not change the records meanwhile |
| "ACME challenge … 404" on a custom domain | The domain points somewhere Firebase cannot answer the certificate challenge from (for `www`, a CNAME to the apex instead of to `project-1a10fe9c-31e3-41b7-bfa.web.app`). Use exactly the records Firebase shows |
| HTTPS fails on the domain right after setup | The certificate is still being issued (minutes to hours, up to 24 h). The `.web.app` address works meanwhile |
