# Flathub

The app is not on Flathub yet. This file says how to test the Flathub-style manifest and how to submit the app later. Nothing here is automatic, and nothing is submitted.

## The Flathub-style manifest

`build-aux/flathub/me.dusansimic.DisplayAlignment.json` is the manifest as Flathub builds it. It differs from `build-aux/me.dusansimic.DisplayAlignment.json` (the release manifest that CI uses) in the app source only:

| | Release manifest (CI) | Flathub manifest |
| --- | --- | --- |
| App source | `type: dir`, the checked-out tag | `type: git`, the GitHub URL, `tag` and `commit` |
| Version | `git describe` in the copied `.git` | `git describe` in the git checkout of the tag |
| Release list | tags in the copied `.git` | all tags (`disable-shallow-clone: true`) |
| `cargo-sources.json` | next to the manifest's parent (`../`) | next to the manifest (root of the Flathub repo) |

`tag` and `commit` are placeholders (`v0.1.0` and `REPLACE_WITH_COMMIT_SHA_OF_TAG`). Flathub wants both: the tag for readability, the commit as the real pin. Get the commit of the tag with `git rev-parse v0.1.0^{commit}` (not the id of the tag object).

### Local test

Do this against a clone, not in your working copy, so no tag has to exist in your working repository:

```sh
git clone . /tmp/da-flathub-test && cd /tmp/da-flathub-test
git tag -a v0.1.0 -m "Test"                              # only in the clone
sed -e "s#https://github.com/dusansimic/display-alignment.git#file:///tmp/da-flathub-test#" \
    -e "s#REPLACE_WITH_COMMIT_SHA_OF_TAG#$(git rev-parse v0.1.0^{commit})#" \
    build-aux/flathub/me.dusansimic.DisplayAlignment.json > build-aux/flathub/local-test.json
flatpak-builder --user --force-clean --jobs=8 --install-deps-from=flathub _build-fh build-aux/flathub/local-test.json
flatpak build _build-fh display-alignment --version      # display-alignment 0.1.0
grep '<release' _build-fh/files/share/metainfo/*.metainfo.xml
```

`mise run flatpak:flathub` builds `build-aux/flathub/me.dusansimic.DisplayAlignment.json` as it is. That works only after the real tag exists on GitHub and the `commit` field is filled in.

## Submit to Flathub (after the first stable release)

Do this after `v0.1.0` is released and the manual tests passed. Documentation: <https://docs.flathub.org/docs/for-app-authors/submission>.

1. Check the prerequisites:
   - The application ID `me.dusansimic.DisplayAlignment` starts with `me.dusansimic`, so Flathub expects that you control the domain `dusansimic.me` (verification file at `https://dusansimic.me/.well-known/org.flathub.VerifiedApps.txt`). If you do not want that, rename the ID to `io.github.dusansimic.DisplayAlignment` before the first release: the ID is in `meson.build`, the data files, the manifests and the tests, so this is a big change. Decide before `v0.1.0`.
   - The metainfo passes `appstreamcli validate` and has screenshots at public URLs (it uses `raw.githubusercontent.com/.../main/data/screenshots/`; Flathub mirrors them).
2. Prepare the files. In a new directory:
   ```sh
   git show v0.1.0:build-aux/flathub/me.dusansimic.DisplayAlignment.json > me.dusansimic.DisplayAlignment.json
   git show v0.1.0:build-aux/cargo-sources.json > cargo-sources.json
   sed -i 's#"../cargo-sources.json"#"cargo-sources.json"#' me.dusansimic.DisplayAlignment.json
   ```
   Then set `commit` to `git rev-parse v0.1.0^{commit}`. Keep `tag` as `v0.1.0`.
3. Build and lint it with the Flathub tools:
   ```sh
   flatpak-builder --user --force-clean --install-deps-from=flathub --repo=repo build me.dusansimic.DisplayAlignment.json
   flatpak run --command=flatpak-builder-lint org.flatpak.Builder manifest me.dusansimic.DisplayAlignment.json
   flatpak run --command=flatpak-builder-lint org.flatpak.Builder repo repo
   ```
4. Fork <https://github.com/flathub/flathub>, create a branch from `new-pr` (not `master`), add the two files, and open a pull request to `new-pr` titled `Add me.dusansimic.DisplayAlignment`. Follow the pull request template.
5. Explain the permission in the PR text. Suggested text:

   > Display Alignment lines up the monitors of a multi-monitor setup. It has to read the display layout and set the position of a monitor. On GNOME the only interface for this is `org.gnome.Mutter.DisplayConfig` (the same one GNOME Settings uses). There is no portal for it. The app asks for `--talk-name=org.gnome.Mutter.DisplayConfig` and nothing else on the bus. It also needs `--socket=wayland` and `--device=dri` for its window. The layout changes go through GNOME Shell's own "Keep changes?" dialog, with a revert timer. The app has no network access and no file access.

   If the linter reports the permission, answer in the PR and ask for an exception (the exceptions live in <https://github.com/flathub-infra/flatpak-builder-lint>). If Flathub rejects the permission, the fallback is an own Flatpak repository (the release bundles already work) or a COPR RPM.
6. A reviewer builds the app and may ask for changes. After the merge, Flathub creates the repository `flathub/me.dusansimic.DisplayAlignment` and you get an invitation to it. Accept it.

## Updates after acceptance

Add `x-checker-data` to the `display-alignment` source in the Flathub repository (not needed in the GitHub repository):

```json
{
  "type": "git",
  "url": "https://github.com/dusansimic/display-alignment.git",
  "tag": "v0.1.0",
  "commit": "<sha>",
  "disable-shallow-clone": true,
  "x-checker-data": {
    "type": "git",
    "tag-pattern": "^v([\\d.]+)$"
  }
}
```

The pattern accepts stable tags only (`v0.1.0`, not `v0.1.0-rc.1`, because `-rc.1` does not match `[\d.]+`). The Flathub data checker opens a pull request for each new stable tag, with the new `tag` and `commit`. Before you merge it:

- If `Cargo.lock` changed, regenerate `cargo-sources.json` with `mise run sources:gen` in the app repository at that tag, and copy the file to the Flathub repository. The checker does not do this.
- Wait for the Flathub test build. Install the test build and run the quick manual tests.
- Merge. The build is published after a few minutes (the "buildbot").
