---
name: merge-all-prs
description: Push every open pull request of the repo through to a squash merge, one at a time.
disable-model-invocation: true
---

# Merge all PRs

Drive every open, non-draft pull request of `Amaroke/Jellynas` to a squash
merge. The `main` ruleset gates each merge: squash only, linear history, branch
up to date with `main`, every required check green, every review thread
resolved. Satisfy the ruleset, never bypass it: merge with `--squash` alone,
never `--admin`, and push only to pull request branches.

Each merge makes every other branch stale, so work the pull requests
sequentially, oldest first, and finish one before touching the next.

## 1. List

```sh
gh pr list --state open --json number,title,headRefName,isDraft,author \
  --jq 'sort_by(.number)[] | select(.isDraft | not)'
```

Drafts stay open with the reason `draft`.

## 2. Drive each pull request

Loop on one pull request until it is merged or left open with a reason. Post a
one-line progress update to the user as each pull request starts, at each
stage below, and as it ends merged or left open.

**Update.** Bring the branch up to date with `main`:

```sh
gh pr update-branch <n>
```

On a conflict, rebase in a throwaway worktree, resolve with the
`resolving-merge-conflicts` skill, push, and remove the worktree:

```sh
git fetch origin main <branch>
git worktree add ../pr-<n> origin/<branch>
git -C ../pr-<n> rebase origin/main
git -C ../pr-<n> push --force-with-lease origin HEAD:<branch>
git worktree remove ../pr-<n>
```

**Checks.** Wait for the required checks:

```sh
gh pr checks <n> --required --watch --fail-fast
```

Renovate's `minimumReleaseAge` shows as a pending `renovate/stability-days`
status. It is not a required check: merge a Renovate pull request without
waiting for it.

On a red check, read the failing job with `gh run view <run-id> --log-failed`,
push a fix to the branch from a worktree as above, and wait again. After three
red rounds, leave the pull request open with the failing check as the reason.

**Threads.** List the unresolved review threads:

```sh
gh api graphql -F owner=Amaroke -F repo=Jellynas -F n=<n> -f query='
query($owner: String!, $repo: String!, $n: Int!) {
  repository(owner: $owner, name: $repo) {
    pullRequest(number: $n) {
      reviewThreads(first: 100) {
        nodes { id isResolved path comments(first: 20) { nodes { body } } }
      }
    }
  }
}' --jq '.data.repository.pullRequest.reviewThreads.nodes[]
  | select(.isResolved | not)'
```

Settle each one: push the fix it asks for, or reply on it when no change is
due. Then resolve it:

```sh
gh api graphql -F id=<thread-id> -f query='
mutation($id: ID!) { resolveReviewThread(input: {threadId: $id}) {
  thread { isResolved } } }'
```

A pushed fix reruns the checks: go back to **Checks**.

**Merge.** Once the branch is up to date, the required checks are green and no
thread is open:

```sh
gh pr merge <n> --squash
```

A merge refused because the branch went stale sends the pull request back to
**Update**.

## 3. Clean up branches

A branch is dead once its last pull request is merged or closed and no open
pull request uses it. `main`, `renovate/` branches and branches that never had a
pull request stay.

On the repo, list the branches and check each one's pull requests:

```sh
gh api repos/Amaroke/Jellynas/branches --paginate --jq '.[].name'
gh pr list --head <branch> --state all --json number,state
```

Delete each dead branch:

```sh
git push origin --delete <branch>
```

Locally, drop the throwaway worktrees left by step 2, prune, and delete every
branch whose upstream is gone. Squash merges leave no ancestry, so delete with
`-D`. A branch checked out in a worktree stays.

```sh
git worktree prune
git fetch --prune origin
git for-each-ref refs/heads --format='%(refname:short) %(upstream:track)' \
  | awk '$2 == "[gone]" { print $1 }'
git branch -D <branch>
```

## 4. Follow the deploy

A merge reaches the NAS only once the CI of `main` has built the images and
doco-cd pulled them. Wait for the CI run of the last merge:

```sh
gh run list --branch main --limit 1 --json databaseId --jq '.[0].databaseId'
gh run watch <run-id> --exit-status
```

doco-cd polls `main` every minute, but not from 3:00 to 4:00. Once its log
shows a job completed on the last commit of `main`, check that every running
container runs the latest version: the image its compose file names, and the
image that tag points to now. One heredoc pulls the Clone and prints each
stale container:

```sh
ssh jellynas sudo sh -s <<'NAS'
cd /mnt/tank/jellynas
git -c safe.directory=/mnt/tank/jellynas pull --ff-only -q
git -c safe.directory=/mnt/tank/jellynas log -1 --format=%H
docker logs --since 30m doco-cd 2>&1 | grep -E 'revision|completed|error' | tail -4
wanted=$(sed -n 's/^ *image: *//p' services/*/compose.yaml | tr -d '"')
for c in $(docker ps --format '{{.Names}}'); do
  image=$(docker inspect "$c" --format '{{.Config.Image}}')
  echo "$wanted" | grep -qxF "$image" || { echo "stale $c: runs $image"; continue; }
  [ "$(docker inspect "$c" --format '{{.Image}}')" = \
    "$(docker image inspect "$image" --format '{{.Id}}')" ] || echo "stale $c: old $image"
done
NAS
```

The step is done when doco-cd completed a job on the last commit of `main` and
no container prints as stale. Bring each stale one up to date:

- **doco-cd** deploys itself from the Clone, never from `main`, so a new
  version of doco-cd always prints as stale after its merge:

  ```sh
  ssh jellynas 'sudo docker compose -f /mnt/tank/jellynas/services/doco-cd/compose.yaml up -d'
  ```

- **Any other container** is recreated by doco-cd: run
  `sudo docker restart doco-cd`, wait for its next completed job, and check
  again. A container still stale after that goes in the report. Recreate the
  `jellynas` project only through doco-cd: its services read
  `/jellynas/.env`, which exists only inside doco-cd, so a `docker compose up`
  from the Host starts them without their keys.

A container stopped by its Shutdown switch is not running, so it is not
checked, and it stays stopped.

## 5. Report

The run is done when every pull request from step 1 is merged or left open
with a reason, every dead branch is deleted, and every running container is on
the latest version. Show one table of pull requests, then the deleted branches,
local and remote, then the containers brought up to date and those still stale:

| PR  | Title | Result                       |
| --- | ----- | ---------------------------- |
| #n  | title | merged, or left open: reason |
