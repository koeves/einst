#!/usr/bin/env bash
# Close the issues a release fixes. Pull requests merge into dev, where
# GitHub ignores closing keywords, so after a release this closes every open
# issue of this repository that a pull request in the release names with
# "Closes", "Fixes" or "Resolves" (`#N` or `owner/repo#N`), with a comment
# naming the release. The dreist-commons pull requests that came in with the
# `commons` submodule since the previous release count too; there `#N` is an
# issue of dreist-commons, so only `owner/repo#N` names one of this repository.
#
# Usage: close-issues.sh vX.Y.Z (run in a full checkout at the release tag,
# the submodule included).
# `GH` replaces gh (tests).
set -euo pipefail

gh=${GH:-gh}
tag=$1
repo=${GITHUB_REPOSITORY:?}
prev=$(git tag --list 'v[0-9]*' --sort=-v:refname | grep -vxF "$tag" | head -n 1 || true)
range=${prev:+$prev..}$tag

# The issues named by the pull requests of repository $1 whose commits are in
# range $3 of the checkout $2.
named() {
  local from=$1 dir=$2 range=$3 prs pr ref
  prs=$(git -C "$dir" rev-list --no-merges "$range" | while read -r sha; do
    "$gh" api "repos/$from/commits/$sha/pulls" --jq '.[].number'
  done | sort -un)
  for pr in $prs; do
    "$gh" api "repos/$from/pulls/$pr" --jq '.body // ""' |
      { grep -oiE '\b(close[sd]?|fix(e[sd])?|resolve[sd]?):?[[:space:]]+([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)?#[0-9]+' || true; } |
      sed -E 's/^[^[:space:]]+[[:space:]]+//' |
      while read -r ref; do
        case "$ref" in
          ("#"*) if [ "$from" = "$repo" ]; then echo "${ref#\#}"; fi ;;
          ("$repo#"*) echo "${ref#*#}" ;;
        esac
      done
  done
}

issues=$(named "$repo" . "$range")

# dreist-commons: from the previous release's submodule commit to this one's.
new=$(git rev-parse -q --verify "$tag:commons" || true)
old=${prev:+$(git rev-parse -q --verify "$prev:commons" || true)}
if [ -n "$new" ] && [ -n "$old" ] && [ "$new" != "$old" ]; then
  url=$(git -C commons remote get-url origin)
  shared=$(echo "${url%.git}" | sed -E 's#^.*[/:]([^/:]+/[^/]+)$#\1#')
  issues+=$'\n'$(named "$shared" commons "$old..$new")
fi
issues=$(sort -un <<<"$issues")

for n in $issues; do
  state=$("$gh" api "repos/$repo/issues/$n" --jq 'if .pull_request then "pr" else .state end' 2>/dev/null || echo missing)
  if [ "$state" = open ]; then
    "$gh" api -X POST "repos/$repo/issues/$n/comments" -f body="Released in $tag." >/dev/null
    "$gh" api -X PATCH "repos/$repo/issues/$n" -f state=closed -f state_reason=completed >/dev/null
    echo "Closed #$n (released in $tag)."
  fi
done
