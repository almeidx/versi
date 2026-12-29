# Versi

Versi is a native Rust/Iced application for managing Node.js versions through
the fnm, nvm, and pnpm backends. The Cargo workspace separates the GUI, backend
contracts, backend implementations, shell integration, and shared core logic.
Linux and macOS are the supported platforms.

Use `README.md` for build/setup instructions and the workspace manifests for
current dependencies. Keep this file focused on architectural contracts that
are easy to break across crates.

## Workspace boundaries

- `crates/versi-backend` defines `BackendProvider`, `VersionManager`, the shared
  backend types (versions, shells, shell-init flags), and the process,
  environment and installer helpers backends share. GUI and shell code must
  depend on these abstractions, not a concrete backend crate.
- `crates/versi-{fnm,nvm,pnpm}` contain backend-specific detection, commands,
  parsing, and shell integration.
- `crates/versi-shell` owns shell detection, configuration, and verification.
  Keep it parameterized by backend-specific labels, markers, binaries, and
  flags.
- `crates/versi-core` owns backend-independent remote metadata, application
  update logic, and the application's identifiers and data paths.
- `crates/versi` owns the Iced application. State lives under `state/`, events
  in `message.rs`, the single `update` match in `app/update.rs` with handlers
  under `app/`, rendering under `views/`, and every colour and widget style in
  `theme.rs`. `plan.rs` holds the pure logic behind the quick actions and
  `shortcuts.rs` the keyboard shortcuts, for both the key handler and the
  shortcut list.
- `packaging/nfpm.yaml` describes the Arch Linux, RPM and Debian packages, which
  `scripts/package.sh` builds around one release binary; they install the
  desktop entry and icons under `data/`. CI builds that binary on Ubuntu 24.04,
  so it runs on every distribution with glibc 2.39 or newer. Linux releases are
  only these packages, signed and published to the pacman, dnf and apt
  repositories at `pkgs.almeidx.dev`, so the in-app updater applies updates on
  macOS alone. The version lives in `Cargo.toml`;
  `.github/scripts/bump-version.sh` changes it.

When adding a backend, implement the backend traits and add it to `BackendKind`
(`ALL` and `provider()`); everything that enumerates or looks up backends goes
through those two. What a backend offers the UI (shell-init flags, a single
global version) it declares through `VersionManager`. Use an existing backend as
a behavioral reference without leaking its command syntax into shared crates.

## Application invariants

- Blocking process, filesystem, and network work must run outside view code and
  return through Iced `Task<Message>` flows. Views remain deterministic
  renderings of state.
- Every install, uninstall, and set-default goes through the operation queue.
  Installs may run concurrently, except with a backend that holds a single
  version, where each replaces the last; uninstall and set-default are
  exclusive. Quick actions (Update All, Clean Up, per-major update and removal)
  queue their steps as one batch, one started meanwhile joins it, and the first
  failed step cancels the steps that have not started, except those the user
  also asked for on their own. A quick action with a single step is queued on
  its own and joins no batch.
- Quick actions never uninstall the default version unless the user named it
  explicitly in a confirmation dialog.
- Preserve typed errors through backend, shell, platform, and application
  layers. Avoid introducing string-only domain errors or erasing context with
  `to_string()` before the UI/logging boundary.
- Settings changes must preserve migrations and unknown/legacy-safe behavior.
  Shell configuration writes must retain their marker and verification
  safeguards.
- Use inline state, disabled controls, or contextual text for actionable UI
  feedback. Failed asynchronous operations are reported in the strip above the
  status bar.
- Keep platform-specific code behind `app/platform` (and `versi-core` for what
  the update and advisory data call the platform); avoid spreading OS checks
  through shared application logic.
- `main` resolves the application paths once and passes them down, and the app
  owns the background savers that write settings and the version cache. Nothing
  else looks paths up, so tests run handlers without touching the user's files.
- Whatever is derived from the installed versions, the remote data, or the date
  (available updates, security findings, launcher badge, tray) is brought up to
  date in `Versi::refresh_derived`; call it after changing any of them.
- A request that a newer one can supersede is a `FetchState`: it numbers the
  requests, drops stale responses, and aborts what it abandons.
- The app builds the HTTP client, with the user agent, and passes it to the
  library crates. Only a `VersionManager` query that needs the network builds
  its own, as the trait hands it none.

## UI conventions

The app should read as a desktop application, not a web page: sidebar,
toolbar, flat table, status bar, modal dialogs, context menus.

- Dense and flat: 13px text, 1px separators, small radii. No cards, pills,
  badges, banner stacks, or floating toasts.
- Standard controls: push buttons, checkboxes, drop-downs. One filled primary
  (or destructive) button per dialog at most; everything else is a plain push
  button.
- Colour carries meaning only: accent for selection and the default version,
  warning for end-of-life and vulnerabilities, danger for failures and
  destructive confirmations. Styles come from `theme.rs`; views do not build
  colours.
- Destructive actions on more than one version, or on the default version,
  confirm in a dialog that lists exactly what will be removed.

## Keeping it small

Prefer deleting to adding. No tunables without a UI, no wrapper layers that only
forward calls, no traits or generics with a single user, no tests of constants,
wording, or derived impls. A test should fail for a bug a user could notice.

## Validation

Run targeted crate tests while iterating. Before completing cross-crate or
application changes, use the same core gates as CI:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all
```

Run ignored backend integration tests only when changing the corresponding real
backend interaction; they can require installed tools or external access.

`CLAUDE.md` is a symlink to this file. Edit `AGENTS.md` and preserve the symlink.
