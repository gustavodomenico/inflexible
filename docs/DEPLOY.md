# Deploying the playground

How the code gets from a local checkout to **https://inflexible.dev**: how it works on every
push, the one-time setup that made it work, and what to do when something goes wrong.

## Overview

```
local checkout ──git push──▶ GitHub (main) ──▶ GitHub Actions ──▶ Firebase Hosting ──▶ inflexible.dev
                                               test + build       static files        DNS at GoDaddy
```

- The playground is a **static site**. The front end and the interpreter are compiled to
  WebAssembly and run in the browser, in a Web Worker, so there is no server to deploy, only
  files: `playground/dist`.
- **Every push to `main`** runs `.github/workflows/deploy-playground.yml`. It tests the
  workspace, builds the playground and publishes `playground/dist` to Firebase Hosting. If any
  step fails, nothing is published and the site keeps the previous version.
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
| `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test` | Nothing is published unless the workspace is clean and every test passes |
| `npm ci` in `playground/` | Installs exactly what the lockfile says |
| `npm run build` | Builds the WebAssembly module, type checks the TypeScript and bundles into `playground/dist` |
| `FirebaseExtended/action-hosting-deploy@v0` | Uploads `playground/dist` to the `live` channel of the Firebase project |

### The files involved

| File | Content |
|---|---|
| `.github/workflows/deploy-playground.yml` | the workflow above |
| `firebase.json` | what Firebase Hosting serves: `playground/dist`, with long-lived caching for `/assets/**` (file names there contain a content hash, so a new build gets new names) |
| `.firebaserc` | the Firebase project the CLI uses by default: `project-1a10fe9c-31e3-41b7-bfa` |
| GitHub secret `FIREBASE_SERVICE_ACCOUNT` | the JSON key the workflow deploys with. It lives only in GitHub, never in the repository |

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
| `https://inflexible.dev` | the playground |
| `http://inflexible.dev` | 301 to `https://inflexible.dev/` |
| `https://www.inflexible.dev` | 301 to `https://inflexible.dev/` |
| `https://project-1a10fe9c-31e3-41b7-bfa.web.app` | the playground (Firebase's default address, still served) |

## Operations

### Publish by hand

Only needed if GitHub Actions is down. It uses your own Firebase login instead of the service
account:

```sh
npm install -g firebase-tools   # once
firebase login                  # once
(cd playground && npm ci && npm run build)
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
