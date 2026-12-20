# GitHub settings

These settings protect `main` and the release tags. You set them in the GitHub UI, or with `gh api`. The agent that prepared this file did not change any setting.

Repository: `dusansimic/display-alignment`. All steps need the Admin role (you are the owner).

## 1. Names of the required checks

GitHub shows the job `name:` from `.github/workflows/ci.yml`. A matrix job shows the name with the matrix values filled in. Use these names exactly:

| Job id | Name in GitHub (required check) |
| --- | --- |
| `check` | `Lint, test, validate` |
| `deny` | `cargo-deny` |
| `flatpak` (x86_64) | `Flatpak Devel (x86_64)` |
| `flatpak` (aarch64) | `Flatpak Devel (aarch64)` |
| `integration` | `Integration (headless Mutter)` |

A check can only be selected in the UI after it has run once in this repository (within the last 7 days). Open one pull request, or push to `main`, and wait for CI before you set the rule.

`release.yml` runs the same jobs through `uses: ./.github/workflows/ci.yml`. In that run, they show as `CI / Lint, test, validate` and so on. Those names are not used by the rules, because tags are not subject to branch rules.

## 2. Ruleset for `main`

Use a ruleset (Settings > Rules > Rulesets), not the older "branch protection rule". Rulesets can be tested in "Evaluate" mode and have a bypass list.

Choose one variant.

### Variant A: pull requests only (recommended once CI is stable)

Nobody pushes directly to `main`, not even you.

1. Settings > Rules > Rulesets > New ruleset > New branch ruleset.
2. Ruleset name: `main`. Enforcement status: `Active`.
3. Bypass list: leave it empty.
4. Target branches: Add target > Include default branch.
5. Rules (select):
   - Restrict deletions.
   - Block force pushes.
   - Require a pull request before merging: required approvals `0` (you are the only developer), allowed merge methods `Squash` only (keeps history clean for git-cliff).
   - Require status checks to pass: add the 5 checks from the table above. Leave "Require branches to be up to date before merging" off (a solo repository does not need it, and it forces many CI re-runs).
6. Create.

```json
{
  "name": "main",
  "target": "branch",
  "enforcement": "active",
  "conditions": { "ref_name": { "include": ["~DEFAULT_BRANCH"], "exclude": [] } },
  "bypass_actors": [],
  "rules": [
    { "type": "deletion" },
    { "type": "non_fast_forward" },
    {
      "type": "pull_request",
      "parameters": {
        "required_approving_review_count": 0,
        "dismiss_stale_reviews_on_push": false,
        "require_code_owner_review": false,
        "require_last_push_approval": false,
        "required_review_thread_resolution": false,
        "allowed_merge_methods": ["squash"]
      }
    },
    {
      "type": "required_status_checks",
      "parameters": {
        "strict_required_status_checks_policy": false,
        "required_status_checks": [
          { "context": "Lint, test, validate" },
          { "context": "cargo-deny" },
          { "context": "Flatpak Devel (x86_64)" },
          { "context": "Flatpak Devel (aarch64)" },
          { "context": "Integration (headless Mutter)" }
        ]
      }
    }
  ]
}
```

### Variant B: you can still push directly to `main`

You push to `main` today. This variant keeps that. The rules apply to everybody else (and to you when you open a pull request), but the Admin role can bypass them.

1. Same steps as Variant A.
2. Bypass list: Add bypass > `Repository admins` (this is you) > mode `Always allow`.

```json
{
  "name": "main (owner can push)",
  "target": "branch",
  "enforcement": "active",
  "conditions": { "ref_name": { "include": ["~DEFAULT_BRANCH"], "exclude": [] } },
  "bypass_actors": [
    { "actor_id": 5, "actor_type": "RepositoryRole", "bypass_mode": "always" }
  ],
  "rules": [
    { "type": "deletion" },
    { "type": "non_fast_forward" },
    {
      "type": "pull_request",
      "parameters": {
        "required_approving_review_count": 0,
        "dismiss_stale_reviews_on_push": false,
        "require_code_owner_review": false,
        "require_last_push_approval": false,
        "required_review_thread_resolution": false,
        "allowed_merge_methods": ["squash"]
      }
    },
    {
      "type": "required_status_checks",
      "parameters": {
        "strict_required_status_checks_policy": false,
        "required_status_checks": [
          { "context": "Lint, test, validate" },
          { "context": "cargo-deny" },
          { "context": "Flatpak Devel (x86_64)" },
          { "context": "Flatpak Devel (aarch64)" },
          { "context": "Integration (headless Mutter)" }
        ]
      }
    }
  ]
}
```

`actor_id: 5` is the built-in Admin role. With the bypass, a direct push to `main` skips the pull request and the checks. This is safe for releases, because `release.yml` runs the full CI again on the tagged commit and publishes only if it passes. Use `Bypass mode: Pull requests only` (`"bypass_mode": "pull_request"`) if you want to push only through pull requests that you merge without waiting for the checks.

### Create it with `gh`

Save one of the JSON blocks as `main-ruleset.json`, then:

```sh
gh api -X POST repos/dusansimic/display-alignment/rulesets --input main-ruleset.json
gh api repos/dusansimic/display-alignment/rulesets          # list them, to get the id
gh api -X PUT repos/dusansimic/display-alignment/rulesets/<id> --input main-ruleset.json   # change it later
```

Tip: create it first with `"enforcement": "evaluate"` and look at Insights > Rule insights. Switch to `"active"` when it behaves as you expect.

## 3. Rulesets for the tags `v*`

Two rulesets, because a bypass applies to all rules of a ruleset. Creating and deleting is for you only. Moving a tag is blocked for everybody, including you.

### 3a. Only you create and delete release tags

1. Settings > Rules > Rulesets > New ruleset > New tag ruleset.
2. Name: `release tags: owner only`. Enforcement: `Active`.
3. Bypass list: `Repository admins`, mode `Always allow`.
4. Target tags: Add target > Include by pattern > `v*`.
5. Rules: Restrict creations, Restrict deletions.

```json
{
  "name": "release tags: owner only",
  "target": "tag",
  "enforcement": "active",
  "conditions": { "ref_name": { "include": ["refs/tags/v*"], "exclude": [] } },
  "bypass_actors": [
    { "actor_id": 5, "actor_type": "RepositoryRole", "bypass_mode": "always" }
  ],
  "rules": [
    { "type": "creation" },
    { "type": "deletion" }
  ]
}
```

### 3b. Nobody moves a release tag

1. New tag ruleset. Name: `release tags: immutable`. Enforcement: `Active`.
2. Bypass list: empty.
3. Target tags: `v*`.
4. Rules: Restrict updates, Block force pushes.

```json
{
  "name": "release tags: immutable",
  "target": "tag",
  "enforcement": "active",
  "conditions": { "ref_name": { "include": ["refs/tags/v*"], "exclude": [] } },
  "bypass_actors": [],
  "rules": [
    { "type": "update" },
    { "type": "non_fast_forward" }
  ]
}
```

```sh
gh api -X POST repos/dusansimic/display-alignment/rulesets --input tags-owner.json
gh api -X POST repos/dusansimic/display-alignment/rulesets --input tags-immutable.json
```

If you push a wrong tag, delete it (allowed for you) and create a new one. Do that before the release finished: a tag that already made a GitHub Release or a Flathub update must not be reused. Use the next version instead.

## 4. Actions settings

Settings > Actions > General:

- Actions permissions: `Allow dusansimic, and select non-dusansimic, actions and reusable workflows`. Allow "GitHub-owned actions" and add the other actions that the workflows use (`jdx/mise-action@*`, `Swatinem/rust-cache@*`, `EmbarkStudios/cargo-deny-action@*`, `flatpak/flatpak-github-actions/*@*`, `orhun/git-cliff-action@*`). Optional: also turn on "Require actions to be pinned to a full-length commit SHA". All workflows already pin to SHAs.
- Workflow permissions: `Read repository contents and packages permissions`. `release.yml` asks for `contents: write` only in the `publish` job.
- Fork pull request workflows: `Require approval for all outside collaborators`.

```sh
gh api -X PUT repos/dusansimic/display-alignment/actions/permissions/workflow \
  -f default_workflow_permissions=read -F can_approve_pull_request_reviews=false
```

## 5. Other settings

- General > Pull Requests: allow only `Squash merging` (default message: pull request title), turn on "Automatically delete head branches".
- Code security: turn on Dependency graph, Dependabot alerts, Secret scanning and Push protection.
- General > Features: Issues on (the About dialog links to the issue tracker).

## 6. Check that the rules work

- Settings > Rules > Rulesets > (ruleset) > Insights shows which pushes the rules blocked or let through.
- Moving a tag is blocked for you too: `git push --force origin v0.1.0` must fail with "Cannot update this protected ref". Do not try it on a real release tag. Try it on a throwaway tag such as `v0.0.1-rc.0` only if you accept that a stray tag may stay in the repository (it fails the release guard and is deleted by you later).
