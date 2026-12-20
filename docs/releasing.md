# Releasing

A pushed annotated tag makes a release. The tag is the only version source: no file in the repository contains the version. `release.yml` never pushes commits or tags.

Only two tag forms are valid:

| Form | Meaning | GitHub Release | Metainfo release list | Flathub |
| --- | --- | --- | --- | --- |
| `vX.Y.Z` | stable | normal, marked "Latest" | yes | updated (bot PR) |
| `vX.Y.Z-rc.N` | release candidate | "Pre-release" | no | no |

`rc.2` sorts before `rc.10`, because there is a dot before the number. `-rc1`, `-beta.1` and others fail the guard.

## What `release.yml` does

It starts when a tag `v*` is pushed.

| Job | Permission | What it does |
| --- | --- | --- |
| `guard` | `contents: read` | Runs `scripts/release-guard.sh`: the tag matches the format, it is annotated, its commit is on `main`, and its version is higher than the last stable tag. It outputs `version`, `prerelease` and `previous`. |
| `ci` | `contents: read` | Runs `ci.yml` again on the tagged commit (all 5 checks). |
| `flatpak` | `contents: read` | Builds `build-aux/me.dusansimic.DisplayAlignment.json` (release ID, profile `default`) for x86_64 and aarch64. Installs each bundle and checks that `--version` prints the tag version. Uploads `display-alignment-<version>-<arch>.flatpak`. |
| `notes` | `contents: read` | Makes the release text: the tag message, then the git-cliff changes since the last stable tag. |
| `publish` | `contents: write` | The only job that can write. Downloads the bundles, writes `SHA256SUMS`, runs `gh release create` with the built-in `GITHUB_TOKEN`. Release candidates get `--prerelease --latest=false`; stable tags get `--latest`. |

`publish` runs only if all other jobs passed. If a job fails, no Release exists and you can fix the problem (see "When something fails").

## Version and release text

- App (`--version`, About dialog): `git describe --tags --match 'v*'` at build time. A tag build gives `0.1.0` or `0.1.0-rc.1`.
- Metainfo `<releases>` (GNOME Software "What's new"): `build-aux/gen-releases.py` writes one entry for every annotated stable tag. The tag message is the description.
- GitHub Release text: the tag message plus the grouped Conventional Commits.

The tag message is shown to users in GNOME Software. Write it for users:

- First line: a short title or sentence. Then an empty line.
- Then one short paragraph, or a list with `- ` lines (each line becomes a list item).
- Plain text only. No Markdown headings, no links, no commit hashes, no issue numbers.
- Say what changed for the user, not what changed in the code. Use simple, short sentences.

`mise run tag` opens the editor with the git-cliff notes as a starting point. Rewrite them in user language.

## Checklist: release candidate (`vX.Y.Z-rc.N`)

Use an rc for a dry run of the pipeline or for testing a build on the real machine.

1. `main` is green: the 5 CI checks pass on the commit you will tag.
2. Download `display-alignment-devel-x86_64.flatpak` from that CI run and install it on the ThinkPad.
3. Run the manual tests for an rc (`docs/manual-tests.md`, "When to run"): A, C1, C7, C15, D1, D2, D4. Revert the layout if a test fails.
4. Create the tag on the tested commit:
   ```sh
   git checkout main && git pull --ff-only
   mise run tag v0.1.0-rc.1        # or: git tag -a v0.1.0-rc.1 -m "Release candidate for 0.1.0"
   ```
5. Push the tag: `git push origin v0.1.0-rc.1`.
6. Watch Actions > Release. Then verify (below).

## Checklist: stable release (`vX.Y.Z`)

1. `main` is green. No open bug that blocks the release.
2. The last rc, if there was one, was tested and the notes look right.
3. Install the CI Devel bundle (or the rc bundle) on the ThinkPad and run all tests of `docs/manual-tests.md` that are not "not yet". Fill in the report table. Every test is Pass, or you accept the Fail and write why.
4. Check that no file contains a version, and that the metainfo has the right description, screenshots and OARS rating: `mise run validate`.
5. Check the dependencies: `mise run deny` and `mise run sources:check`.
6. Create the tag on the tested commit (it must be on `main`):
   ```sh
   git checkout main && git pull --ff-only
   mise run tag                # next version from the commits, or give it: mise run tag v0.1.0
   ```
   Write the tag message for users (see above).
7. Look at it once more: `git show v0.1.0`.
8. Push the tag: `git push origin v0.1.0`. Do not push with `--tags`: it pushes every local tag.
9. Watch Actions > Release. Then verify (below).
10. Flathub: see "Flathub".

## Verify the release

1. The Release page shows the right title, the notes (tag message and changes), `Pre-release` for an rc or `Latest` for stable, and 3 files: both bundles and `SHA256SUMS`.
2. Download the files and check them:
   ```sh
   sha256sum -c SHA256SUMS --ignore-missing
   flatpak install --user ./display-alignment-0.1.0-x86_64.flatpak
   flatpak run me.dusansimic.DisplayAlignment --version     # display-alignment 0.1.0
   ```
3. Open About: the version is the same. Run test A on the installed bundle.
4. For the aarch64 bundle: the CI smoke check already ran it. A check on real aarch64 hardware is optional.
5. After the first stable release, check that GNOME Software (or `appstreamcli metainfo-to-news`) shows the release text.

## When something fails

Nothing is published until the `publish` job passes, so a failure before it leaves no Release. The tag stays in the repository.

- Fix the problem on `main` through a normal commit, then make a new tag with the next number (`rc.2`, or the next patch version). This is the safe way. A tag is never moved.
- If the tag itself is wrong (wrong commit, bad message) and no Release exists: delete it on GitHub and locally (`git push --delete origin vX.Y.Z`, `git tag -d vX.Y.Z`), then create it again. The tag rulesets let the owner do this. Never reuse a tag that has a Release or a Flathub update.
- If the Release exists but a bundle is wrong: delete the Release (`gh release delete vX.Y.Z`), then use a new version number.
- Re-run only the failed jobs from the Actions page when the cause was infrastructure (for example a runner problem).

## Flathub

Only stable tags go to Flathub. See [flathub.md](flathub.md) for the first submission.

After Flathub accepted the app:

1. Add `x-checker-data` (type `git`, `tag-pattern: "^v([\\d.]+)$"`) to the app source in `flathub/me.dusansimic.DisplayAlignment`. The exact block is in `flathub.md`.
2. For every stable tag, the Flathub data checker opens a pull request with the new `tag` and `commit`. Review it.
3. If `Cargo.lock` changed in the release, replace `cargo-sources.json` in the Flathub repository with the one from the tag (`mise run sources:gen` at that tag). The checker does not update it.
4. Merge when the Flathub test build is green. Install the test build and run tests A and C1.

Release candidates never reach Flathub, because the pattern does not match `-rc.N`.
