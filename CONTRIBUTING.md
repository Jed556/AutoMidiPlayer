# Contributing

Want to help improve AMP? Thank you! 💖 Please discuss your planned change in an issue or with me or the maintainers before starting, so we can agree on what it should do.

Please follow our [Code of Conduct](CODE_OF_CONDUCT.md) in all project interactions.

## Get Set Up

AMP uses Svelte 5, Tauri v2, and Rust, with development on **`main`**. Follow [Build from Source](README.md#build-from-source) for prerequisites and commands, or see the Wiki's [Getting Started](https://github.com/Jed556/AutoMidiPlayer/wiki/Getting-Started) for platform details and configuration examples.

The main pieces are:

* `src/renderer` - the Svelte interface, with shared types and defaults in `src/shared`.
* `src-tauri` - desktop integration, including MIDI devices, game detection, media controls, and the system tray.
* `crates/amp-core` - MIDI parsing, playback, synthesis, note mapping, transcription and library storage.
* [`native/transcriber`](native/transcriber/README.md) - the MuScriptor CLI worker and build instructions. [amp-model-muscriptor](https://github.com/Jed556/amp-model-muscriptor) and [amp-model-dettato](https://github.com/Jed556/amp-model-dettato) each build their own native worker. The desktop service, draft recovery, catalog management and provider clients live under [`src-tauri/src/converter`](src-tauri/src/converter).

Adding a game, instrument, or keyboard layout? Edit the bundled JSON under `src-tauri/resources/defaults/`. You can try custom mappings in the installed app first; the Wiki explains where to put them.

## Transcription models and providers

Start from [amp-model-template](https://github.com/Jed556/amp-model-template). Run `npm run example` in one terminal and `npm run example:audio` in another. In **Transcription → Models → Add Custom**, connect to `http://127.0.0.1:8765`. Transcribe the generated tone with the progressive and final-only entries. Both should produce the same three notes. The [verification guide](native/transcriber/VERIFICATION.md#local-model-add-ons) covers saved checkpoints, linked models and hosted jobs.

Keep the bundled [MuScriptor](src-tauri/src/converter/models/muscriptor-manifest.json) and [dettato](src-tauri/src/converter/models/dettato-manifest.json) catalogs in sync with the offline manifests from their respective add-on repositories. Check the requested PCM rate, instrument selection, capabilities, weight URLs, sizes and hashes. In each repository, generate its offline manifest with `npm run build` and build its worker with `npm run build:workers`, then run `node scripts/stage-model-addons.mjs` here to test a local build. The [verification guide](native/transcriber/VERIFICATION.md#native-model-packages) covers installation, switching engines and offline use.

The model release signs each platform worker. To verify app updates and signed model workers in local builds, create a Git-ignored `.env.local` at the repository root. Set `AMP_UPDATER_PUBLIC_KEY` to the Tauri updater public key and `AMP_MODEL_PUBLIC_KEYS` to the comma-separated base64 public keys of trusted model publishers. Keep private signing keys in the corresponding release environments.

`pnpm build` and `pnpm build:portable` embed these public keys. Shell and GitHub Actions variables take precedence over the file. Both commands still work without it, but builds without verification keys cannot verify the corresponding downloads.

Keep weights and worker ZIPs out of source control and desktop archives. The desktop package still bundles a MuScriptor fallback for linked GGUF files and older installations. When updating a model, engine or native dependency, update its pin and the manual entries in [the consolidated notices](THIRD-PARTY-LICENSES.md), regenerate the file and review the changes in **About → Licenses**.

## Source manifest versions

Set `templateVersion` to the upstream template release your add-on implements, currently `0.3.2`. Update this field when you adopt a newer template. Your add-on can keep its own independent package version.

* `protocolVersion` identifies the API contract. Keep it at `1` for compatible changes such as moving a preview path on the same HTTPS origin or adding `/api/health`. Increment it for a breaking protocol change.
* Set the optional `minAppVersion` to the first released AMP version that supports a feature your add-on requires, such as its sign-in method. Use a semantic version.
* AMP shows **Outdated Add-on** for an older protocol or missing, invalid, or pre-`0.3.0` template information. It shows **Outdated App** for a newer required app or protocol, or an unsupported sign-in contract. A newer template with a compatible protocol is accepted. Compatible public API paths remain usable in either case.

Official sources publish their current paths at `/manifest.json` on their registered HTTPS origin. AMP refreshes the manifest on connection and caches it for five minutes during use. The application retains the registered source identity, media origins, and account contract.

Public JSON sources protected by Cloudflare can declare `"cloudflare": { "origin": "https://source.example" }` in the manifest. Replace the example with the exact HTTPS origin of the manifest, without a trailing slash. Keep the manifest publicly readable. AMP waits for an HTTP 403 with `cf-mitigated: challenge` before opening a private verification window for a catalog request. Background health checks only report the need for verification. Sources with accounts cannot use this flow.

An external upstream requires a reviewed desktop adapter and an origin pinned in the bundled directory. For BitMidi, the hosted adapter marks an upstream challenge with HTTP 502 and `X-AMP-Verify: cloudflare`, and reports `service.upstream.verificationRequired` on Health. AMP reads the catalog in the user's private browser session while that session is active. A plain 403 or an unmarked 502 never requests verification.

User-installed sources keep the API paths accepted at installation. AMP checks their published version and sign-in method before sending a saved session cookie. Updating the template version in a deployed manifest clears the add-on warning on the next compatible connection check.

To support exact matches before a download, include the SHA-256 digest of the MIDI file as a 64-character hexadecimal `fileHash` or `sha256` on each catalog item. Use the same item ID on browse, search, and detail responses. AMP can read `artist` and `album` as top-level strings or labeled entries in `details`. Public catalog matches use artwork already present in the Discover image cache.

## Source account support

A version 1 MIDI source can declare an optional `auth` object in its public manifest. Use paths on the manifest’s HTTPS origin and issue a dedicated app session. Public catalogs can omit this object.

```json
{
  "auth": {
    "cookieName": "__Host-amp_session",
    "status": "/api/account",
    "authorize": "/account/authorize",
    "exchange": "/api/account/exchange"
  }
}
```

* The cookie tab accepts one `name=value` pair matching `cookieName`. The app verifies it with a `GET` to `status` before saving an active or unverified session. Return HTTP 200 with `{"username":"Pianist","status":"active"}`. Other supported profile states are `unverified`, `restricted`, and `banned`. HTTP 401 reports an expired session, 403 reports restricted access, and 429 pauses authenticated requests to the origin according to `Retry-After`.
* To offer website sign-in, supply both `authorize` and `exchange`. AMP opens the system browser with authorization-code parameters, client ID `automidiplayer`, and an S256 PKCE challenge. Register the exact redirect URI `automidiplayer://source-auth/callback`. After sign-in, return a short-lived, single-use `code` and the original `state` to that URI. Bind the code to the client ID, redirect URI, and challenge.
* At `exchange`, accept a form-encoded POST with `grant_type=authorization_code`, `client_id`, `redirect_uri`, `code`, and `code_verifier`. Validate them and return a successful response with a host-only `Set-Cookie` for the declared `__Host-` name, with `Path=/`, `Secure`, and `HttpOnly`. Set an appropriate lifetime and support server-side revocation.
* AMP attaches the cookie to the source’s account-status and catalog API requests, including requests for preview and download links. Artwork and MIDI file transfers are anonymous. Return a short-lived signed media URL when the file requires authorization.

## Pull Request Process

1. Keep the change focused and explain the problem it solves. Include a small example or reproduction steps when useful.
2. Update the README
3. Run the checks relevant to your change and mention the results. For UI changes, screenshots help; for playback or input changes, say which game, OS, or MIDI device you tried.
4. Keep generated builds, caches, personal settings, MIDI collections, and personal SoundFonts out of the pull request.

Release versions are managed by the project's scripts and workflows. You don't need to bump the version just to open a pull request unless a maintainer asks. Use the commit conventions below so the workflow can determine the appropriate version.

## Commit Messages and Versioning

Use the format `type: description` or `type(scope): description`. For squash merges, the final squash commit message determines the bump, so use the same format for your pull request title.

| Commit | Version change |
| --- | --- |
| A conventional commit with `!` before `:`, such as `feat!: replace the settings format`, or a `BREAKING CHANGE:` / `BREAKING-CHANGE:` line in its body | Major |
| `feat:` | Minor |
| `fix:`, `perf:`, `ref:`, `refactor:`, `ui:` | Patch |
| Other types, such as `docs:`, `chore:`, `ci:`, `build:`, `deps:`, and `test:`, or an unprefixed message | Inherit the current version; no increment unless a conventional commit declares a breaking change |

The [Bump Version workflow](.github/workflows/bump_version.yml) runs on pushes to `main`. Each eligible commit advances the version independently, including commits in the same push or on the same day. For example, starting at `8.0.0`:

```text
fix: release held notes on pause   -> 8.0.1
fix: handle device disconnection  -> 8.0.2
docs: clarify MIDI input setup   -> 8.0.2
feat: add a new instrument        -> 8.1.0
fix: correct its note mapping     -> 8.1.1
```

The workflow writes each commit's version into `package.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, and the workspace `Cargo.lock`. Keep only the root `Cargo.lock` under version control. The workflow also updates `src-tauri/Cargo.lock` in older commits that still contain it.

The workflow amends each eligible commit instead of adding a separate `chore(version)` commit. Commit messages, authors, and both author and committer dates, including timezone offsets, are preserved. Rewritten commits have new SHAs and lose existing commit signatures. Push and Actions-run times are separate from the dates stored in commits.

Commits marked `[skip ci]` or `[ci skip]`, and version/release automation commits, are ignored for version increments. Avoid skip markers on changes that need a bump. Version assignment does not publish a release; release packaging and tags are handled separately.

Preview the calculation locally without changing version files or rewriting commits:

```bash
pnpm version:preview
```

### Releases and Beta Pre-releases

The [Release workflow](.github/workflows/release.yml) publishes packages using the commit-bumped version already in `package.json` by default (`version: current`).

Preparation creates or reuses the release tag. The publisher checks that the tag points to the commit used for the builds before uploading files and again before publishing. If the tag is missing or has moved, publication stops.

* **Stable release (`beta: false`):** Tags and publishes `vX.Y.Z` as the latest release.
* **Beta pre-release (`beta: true`):** Appends `-beta` (for example, `v8.19.3-beta`), marks the GitHub release as a pre-release, and leaves `main` at its commit-bumped version without adding a release commit to the branch. Because the Bump Version workflow already advances `X.Y.Z` on each eligible commit, the next beta uses the next bumped version (for example, `v8.19.4-beta`); if `vX.Y.Z-beta` already exists on another commit, push a version-bumping commit before cutting another beta.
* **Per-beta vs. cumulative stable notes:** Each beta pre-release lists only the changes since the previous release (stable or beta), while the next stable release combines all features, changes, and bug fixes across every intermediate beta since the previous stable release. SemVer ordering (`8.19.3-beta` < `8.19.4-beta` < `8.19.4`) ensures beta testers auto-update cleanly to newer betas and to the final stable release.

### Sync After an Automated Amendment

If you push directly to a managed branch, wait for the workflow to finish before continuing work on that branch. The bot pushes with a lease against the original tip, so it refuses to overwrite a newer push. Maintainers must configure branch rules to allow the workflow's force pushes.

Save the exact tip you are pushing on an unused backup branch. For example, on `main`:

```bash
git branch backup/before-version-amend
git push origin HEAD:main

# After the Bump Version workflow finishes:
git fetch origin
git rebase --onto origin/main backup/before-version-amend main
```

Commit or stash uncommitted edits before rebasing. This moves the local branch onto the amended history and replays only commits made after the saved push tip, if any. Rebasing those additional local commits can change their committer dates. Keep the backup until you have checked the result, and use a fresh backup name for each push. See Git's [upstream rebase recovery guidance](https://git-scm.com/docs/git-rebase#_recovering_from_upstream_rebase) for more detail.

Historical removal of old version-only bump commits is a separate maintainer operation using [backfill-versions.mjs](scripts/backfill-versions.mjs). That tool prepares and verifies a replacement history, saves the original history on a backup branch, and checks that non-version contents and existing staged/working edits are preserved before applying it. It does not push to a remote.

## Check Your Changes

These are the usual checks; pick the ones that cover what you changed:

```bash
# Stage the documentation and check the frontend
pnpm release:docs
pnpm exec tsc --noEmit
pnpm build:frontend

# Run frontend/store and integration regression tests
node --test tests/*.test.mjs

# Test and type-check the native code
cargo test --workspace --lib --locked
cargo test -p amp-core --tests --locked
cargo check --workspace --all-targets --locked

# For license or packaging changes, review the regenerated notices
pnpm licenses:generate
pnpm test:licenses
pnpm test:release
```

For a local [package check](native/transcriber/VERIFICATION.md#checking-desktop-packages), close AMP and run `node scripts/test-desktop-packages.mjs`. This uses disposable updater keys. Keep those builds for testing only. The manual [native workflow](.github/workflows/native-midi.yml) runs the same checks across the release targets.

You can run an individual test file while working on one feature. Use `pnpm dev` to check the desktop app, and `pnpm build` when you need to verify native packaging. A browser capture or automated test doesn't verify physical MIDI input or in-game playback, so include a short manual check when your change depends on those.
