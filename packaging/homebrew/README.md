# `packaging/homebrew`

`folio.rb` is the source of `Casks/folio.rb` in the
**`lulu-loopp/homebrew-folio`** tap, which `brew install --cask
lulu-loopp/folio/folio` reads. `scripts/release/update-manifests.ps1` (or, on the
Mac, `scripts/release/macos/cask.sh`) renders it for a release — `version` and
`sha256`, the hash copied out of `SHA256SUMS-macos.txt`; the URL is built out of
`version` — and the result is committed to the tap (`docs/RELEASING.md`,
"Distribution manifests"). A change to the cask is made here; an edit made in the
tap by hand is taken away by the next release.

The macOS `cask-audit` job in `.github/workflows/ci.yml` gives this file a
throwaway `local/folio-audit` tap and runs Homebrew 7's three gates by token:

```sh
brew style --cask local/folio-audit/folio
brew audit --cask --strict --online --new local/folio-audit/folio
brew livecheck --cask local/folio-audit/folio
```

The job sets `HOMEBREW_NO_AUTO_UPDATE=1` and `HOMEBREW_NO_INSTALL_FROM_API=1`;
the runner and tap are disposable, and no maintainer checkout is used.
`livecheck` follows the latest GitHub release tagged `v<version>-preview` and
returns the manifest version without the tag's `v` and `-preview` parts.

## The hooks (0.4.6, U-2)

- **`postflight_steps`** writes two extended attributes. The first,
  `io.github.lulu-loopp.folio.install`, is on the installed `Folio.app` bundle
  directory: `{"v":1,"manager":"homebrew","uninstall_hook":false}`, the install
  channel marker Folio reads at start (`crates/bt-app/src/install_channel.rs`).
  The second, `io.github.lulu-loopp.folio.caskroom`, records the Caskroom whose
  `Folio.app` link identifies the bundle Homebrew installed. Both run at every
  install, `brew upgrade` and `brew reinstall`, so a bundle copied without its
  extended attributes gets them back at the next of these.
- **`auto_updates true`** tells plain `brew upgrade` to compare the live
  bundle's version, so it does not replace a Folio that has already updated
  itself with an older Caskroom version.
- **`zap`** runs `Folio.app/Contents/MacOS/folio --uninstall-cleanup` with
  `must_succeed: false`, then trashes the update home beside the app
  (`#{appdir}/.Folio.app.folio-update`) and the data folder. There is no
  `uninstall` hook, and the marker says so: Homebrew runs a cask's `uninstall`
  steps on `brew upgrade` and `brew reinstall` too, with nothing that tells a
  step which command it is (E-10). Since Homebrew 7.0.10 the zap's `script:`
  runs before the app is removed, through the Caskroom's link to it (earlier,
  after the app was moved back into the Caskroom); either way the door's exit 2
  (a Folio is running) cannot keep the app: it changes nothing else, and the zap
  goes on. With the app still in place the door leaves the update home beside
  it, so the cask's `trash:`, which runs after the app is removed in both
  orders, names that home (0.4.11 plan row 16).

Checked with no installer by `scripts/ci/check-manager-hooks.ps1` (`ruby -c`
where Ruby is installed), and installed by `scripts/release/check-cask-hooks.sh`
on a Mac with Homebrew.
