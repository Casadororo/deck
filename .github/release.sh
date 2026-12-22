#!/usr/bin/env bash
# Publishes the commit checked out, a merge into main, as a version of deck: a tag vX.Y.Z, which
# `deck update` installs. .github/workflows/release.yml runs it on every merge, and builds the
# tag's release after it; pushing the tag is the only step that leaves the machine. With
# --dry-run, it only says what it would publish.
#
# The version is the next patch after the highest tag, or the one in Cargo.toml when a PR raised
# it past that (a new minor or major). A deck built from a tag says the version in that tag's
# Cargo.toml, so when Cargo.toml says another one, the tag goes on a commit of its own: the merge
# with Cargo.toml and Cargo.lock at the new version. Only PRs reach main, so that commit stays off
# it, kept by its tag. `git pull` does not bring such a tag, so the script fetches the tags of
# origin before it chooses.
set -euo pipefail

dry_run=false
case "${1:-}" in
  "") ;;
  --dry-run) dry_run=true ;;
  *) echo "usage: $0 [--dry-run]" >&2; exit 2 ;;
esac

# The versions among the tags listed, lowest first and without their v: tags like vX.Y.Z, the
# pre-releases (v1.3.0-rc.1) and other tags aside, as `deck update` leaves them.
versions() {
  sed -n 's/^v\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\)$/\1/p' | sort -V
}

if git remote get-url origin >/dev/null 2>&1 && ! git fetch --quiet --tags origin; then
  echo "::warning::Could not fetch the tags of origin; choosing among the ones here"
fi
head=$(git rev-parse --short HEAD)
published=$(git tag --list 'v*' --contains HEAD | versions | head -n 1)
if [ -n "$published" ]; then
  echo "Already published: v$published has $head."
  exit 0
fi

manifest=$(cargo metadata --no-deps --format-version 1 | jq -r '.packages[0].version')
if ! [[ $manifest =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "::error::The version in Cargo.toml, $manifest, is not like 1.2.3"
  exit 1
fi
latest=$(git tag --list 'v*' | versions | tail -n 1)
if [ -z "$latest" ] || [ "$(printf '%s\n' "$latest" "$manifest" | sort -V | tail -n 1)" != "$latest" ]; then
  next=$manifest
else
  IFS=. read -r major minor patch <<<"$latest"
  next=$major.$minor.$((patch + 1))
fi

if $dry_run; then
  if [ "$next" = "$manifest" ]; then
    echo "Would publish deck $next: tag v$next on $head."
  else
    echo "Would publish deck $next: tag v$next on a commit over $head with Cargo.toml and" \
      "Cargo.lock at $next."
  fi
  exit 0
fi

if ! git diff --quiet HEAD; then
  echo "::error::The working tree has changes; a release takes only what is committed"
  exit 1
fi
subject=$(git log -1 --format=%s)
if [ "$next" != "$manifest" ]; then
  perl -0pi -e "s/^version = \"\Q$manifest\E\"/version = \"$next\"/m" Cargo.toml
  perl -0pi -e "s/^name = \"deck\"\nversion = \"\Q$manifest\E\"/name = \"deck\"\nversion = \"$next\"/m" \
    Cargo.lock
  changed=$(git diff --name-only | sort | paste -sd ' ' -)
  if [ "$changed" != "Cargo.lock Cargo.toml" ]; then
    echo "::error::Setting the version to $next changed \"$changed\", not Cargo.lock and Cargo.toml"
    exit 1
  fi
fi
# A deck says the version in its Cargo.toml, and builds only with a Cargo.lock that goes with it:
# both are checked before the tag. Nothing is built here, where the job can write to the
# repository; the workflow builds deck in jobs that cannot, and asks it its version.
says=$(cargo metadata --locked --format-version 1 |
  jq -r '.packages[] | select(.name == "deck" and .source == null) | .version')
if [ "$says" != "$next" ]; then
  echo "::error::Cargo.toml says version \"$says\", not $next"
  exit 1
fi
if [ "$next" != "$manifest" ]; then
  git checkout --quiet --detach
  git commit --quiet --all --message "chore: Release v$next" --message "$subject"
fi
git tag --annotate "v$next" --message "deck $next" --message "$subject"
git push --quiet origin "refs/tags/v$next"

published="Published deck $next: tag v$next on $(git rev-parse --short HEAD)"
if [ "$next" != "$manifest" ]; then
  published="$published, a commit over $head with Cargo.toml and Cargo.lock at $next"
fi
echo "$published."
# The version for the jobs after this one, which build its deck and publish its release.
if [ -n "${GITHUB_OUTPUT:-}" ]; then
  echo "version=$next" >>"$GITHUB_OUTPUT"
fi
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
  echo "$published ($subject)." >>"$GITHUB_STEP_SUMMARY"
fi
