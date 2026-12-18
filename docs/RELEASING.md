# Releasing

`.github/workflows/release.yml` builds the packages; `packaging/` holds a script per platform
that the workflow runs and that also runs by hand on that platform.

The icon is drawn by `tools/icon.py`, which writes `packaging/moody.svg`, the PNGs in
`packaging/icon/`, `Moody.icns`, `moody.ico` and the window's `crates/moody-ui/src/icon.png`.
Change the drawing there, run it on a Mac (for `iconutil`), and commit what it writes.

| Platform | Packages | Signed |
|---|---|---|
| macOS 11+, Apple silicon and Intel | `Moody-X.Y.Z-macos-universal.dmg`, `Moody-X.Y.Z-macos-universal.app.tar.gz` (for the updater) | Developer ID, notarised and stapled, when the secrets below are set |
| Windows 10+, x64 | `Moody-X.Y.Z-windows-x64-setup.exe`, `Moody-X.Y.Z-windows-x64.zip` | no |
| Linux x86_64, glibc 2.35+ (Ubuntu 22.04, Debian 12, Arch and newer) | `moody_X.Y.Z_amd64.deb`, `moody-X.Y.Z-linux-x86_64.tar.gz` | no (checksums) |
| Linux ARM64, glibc 2.35+ (Asahi Linux, Raspberry Pi OS 12) | `moody_X.Y.Z_arm64.deb`, `moody-X.Y.Z-linux-aarch64.tar.gz` | no (checksums) |

## Two repositories

The work happens in this repository, which is private. Releases are published in a public
one, [Moody-Beer-Studios/moody](https://github.com/Moody-Beer-Studios/moody), as one commit per
release with no history before it. `tools/publish.sh` makes that commit from `git archive`,
so what `.gitattributes` marks `export-ignore` (notes, the design workflow, the spikes) stays
here, and it is written by GitHub's no-reply address. The public repository takes issues;
its pull requests are switched off (Settings → General → Features).

The site (`site/`: the landing page and the user docs) goes with each release to a second
public repository, `Moody-Beer-Studios/moody-beer-studios.github.io`, whose main branch Pages
serves at https://moody-beer-studios.github.io/. `tools/publish.sh` commits it there only when
it changed.

The Release workflow runs in the public repository, where Actions minutes are free, so its
secrets (below) are set there.

## Making a release

1. Set the version in `Cargo.toml` (`[workspace.package] version`), give it a section in
   `CHANGELOG.md` (`## 0.2.0`, then what changed), and merge.
2. On master, `tools/publish.sh` commits that tree to a clone of the public repository in
   `target/publish` and tags it `vX.Y.Z`. Look it over (`git -C target/publish show --stat`),
   then `tools/publish.sh --push`. A suffix (`v0.2.0-rc.1`, `v0.1.0-alpha.1`) makes a
   pre-release.
3. The tag starts the Release workflow there, which builds everything and makes a **draft**
   release with the packages and `SHA256SUMS.txt`. A tag that does not match `Cargo.toml`
   stops it, as do missing Apple secrets: a release is never unsigned on macOS.
4. Look the draft over on GitHub (Releases), with the version's part of `CHANGELOG.md` as its
   notes and a `.sig` beside each file the updater takes, and publish it. Copies of Moody that
   look for new versions find it within a day.

The tag is the only push that starts the workflow. A dry run, here or in the public repository (the same builds, kept for 14 days
as the run's artifacts, and no release) is run by hand from any branch: `gh workflow run
release.yml --ref <branch>`, or **Run workflow** on its page.

## macOS signing

The secrets go in the repository's Settings → Secrets and variables → Actions:

| Secret | What |
|---|---|
| `APPLE_CERTIFICATE` | The *Developer ID Application* certificate with its key, exported from Keychain Access as a `.p12`, in base64: `base64 -i cert.p12 \| pbcopy` |
| `APPLE_CERTIFICATE_PASSWORD` | The password the `.p12` was exported with |
| `APPLE_API_KEY` | An App Store Connect API key (Users and Access → Integrations → Team Keys, role Developer), the `.p8` in base64 |
| `APPLE_API_KEY_ID` | That key's id |
| `APPLE_API_ISSUER` | The issuer id shown above the list of keys |

The certificate is made in Xcode: Settings → Accounts → the team → Manage Certificates → + →
Developer ID Application (only the account holder can). Without the secrets the app is signed
ad hoc, as in dry runs before they were set.

The app runs with the hardened runtime and `packaging/macos/entitlements.plist`: recording,
loading plug-ins signed by others, and memory a plug-in writes code into. A plug-in that
loads in a build from `cargo run` but not in the signed app points at those entitlements.

## What a tester sees

- **macOS**, signed: opens as any app downloaded from the web, after the usual "downloaded
  from the internet" question. Unsigned (a dry run without the secrets): right-click → Open,
  or System Settings → Privacy & Security → Open Anyway.
- **Windows**: SmartScreen says "Windows protected your PC" → More info → Run anyway. It does
  so for every new app, signed or not, until enough people have run it; a certificate only
  names the publisher. When the repository is public, SignPath Foundation signs open-source
  projects for free; it is a step in `packaging/windows/package.sh` before the `.zip`.
- **Linux**: `sudo apt install ./moody_X.Y.Z_amd64.deb` on Debian and Ubuntu. Elsewhere (Arch,
  Fedora) the `.tar.gz` unpacks into `~/.local`, menu entry and icon included:
  `tar -xzf moody-X.Y.Z-linux-aarch64.tar.gz --strip-components=1 -C ~/.local`, then
  `moody` (with `~/.local/bin` on the PATH). Both need ALSA (`libasound2`, `alsa-lib`; through
  PipeWire, `pipewire-alsa`) and a desktop with Vulkan or OpenGL.

## Updates

Moody installs its own updates (`crates/moody-update`, the design page's `#updates`). Once a day,
when the person said yes on the first start, it asks GitHub for the public repository's releases
list, downloads the newest release's file for its platform with its `.sig`, and checks the
signature against the public key built into it (`crates/moody-update/src/key.hex`). One that does
not verify is thrown away. The file goes in when Moody quits: the `.app` is swapped on macOS, the
setup runs silently on Windows (per user, no UAC), and a `~/.local` install is unpacked over on
Linux; a `.deb`, the disk image or a folder Moody can't write only says that the version is out.

The release workflow signs the files with the secret `UPDATE_SIGNING_KEY` and refuses a release
without it, or with a key that is not `key.hex`'s. The key pair is made once, on a Mac:

1. `tools/update-key.sh` writes the public key into `key.hex` (commit and merge it) and the private
   key to `~/moody-update-key.pk8`.
2. `base64 <~/moody-update-key.pk8 | gh secret set UPDATE_SIGNING_KEY -R Moody-Beer-Studios/moody`.
3. Keep the `.pk8` in a password manager and delete the file. Losing it means a release with a new
   key, which people install by hand.

## When something goes wrong

Each run of the window writes a log (`crates/moody-log`): `~/Library/Logs/Moody/moody.log` on
macOS, `%LOCALAPPDATA%\Moody\Logs` on Windows, `~/.local/state/moody` on Linux, with the four
runs before it as `moody.1.log` to `moody.4.log`. Its first line names the version, the commit
of a release build and the system. A tester finds it with Help → Show Moody's logs.

A crash leaves a report (`crates/moody-report`) in `Reports` beside the logs: a panic with its
backtrace, or on macOS what the system wrote of a crash that ended Moody at once (a plug-in in
its process, a stack overflow). At the next start the feedback window opens on it: the tester
can add what they were doing and an address, and Send sends it to Moody's project at Sentry
(EU), or Don't send throws it away. The setting `crash_reports` (Settings → Reports) can send
reports without asking, or keep none. Help → Send feedback… opens the same window for a
problem or an idea, with the log and a picture of the window if the tester ticks them.

Nothing is sent without Send (or `crash_reports = "send"`): the Sentry client only writes
reports to disk, with no sessions, release health or tracing. A report holds what went wrong,
the version, the system and the end of the log, with the home folder written `~` and without
the computer's name; the window lists what goes before it goes.

The release workflow sends the macOS builds' debug info (`moody.dSYM`, kept out of the app) to
Sentry, so that a report's backtrace has files and lines. It needs the secret
`SENTRY_AUTH_TOKEN`: an organisation token from Sentry's Settings → Developer Settings →
Organization Tokens. Without it the step says so and the release goes on.

## Not yet

- An AppImage or Flatpak, a package for Arch, and Windows on ARM.
