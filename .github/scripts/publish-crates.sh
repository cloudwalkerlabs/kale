#!/usr/bin/env bash
set -euo pipefail

version=$1
shift
commit=$(git rev-parse HEAD)
archive=$(mktemp)
trap 'rm -f "$archive"' EXIT

# A rerun can resume after an upload or an index polling timeout. Only reuse
# crates packaged from this release commit.
for package in "$@"; do
    status=$(curl --silent --show-error --location --retry 3 --max-time 30 \
        --output "$archive" --write-out '%{http_code}' \
        "https://static.crates.io/crates/$package/$package-$version.crate")
    case "$status" in
        200)
            published_commit=$(tar -xOf "$archive" "$package-$version/.cargo_vcs_info.json" |
                jq -er 'select(.git.dirty != true) | .git.sha1')
            if [[ "$published_commit" != "$commit" ]]; then
                echo "$package $version was published from $published_commit, expected $commit" >&2
                exit 1
            fi
            echo "$package $version is already published from this commit"
            ;;
        403|404)
            # The static file endpoint can return 403 for missing objects.
            # CI already built the release commit. A verification build can
            # hit a cached 404 for a dependency we just published.
            cargo publish --locked --no-verify -p "$package"
            ;;
        *)
            echo "Could not check $package $version on crates.io (HTTP $status)" >&2
            exit 1
            ;;
    esac
done
