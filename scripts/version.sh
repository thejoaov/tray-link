#!/usr/bin/env bash
set -euo pipefail

# Usage: ./scripts/version.sh <patch|minor|major|semver>
# Examples:
#   ./scripts/version.sh patch
#   ./scripts/version.sh minor
#   ./scripts/version.sh 2.1.0

VERSION_INPUT="${1:?Usage: $0 <patch|minor|major|semver>}"

# Bump the root version without creating a git commit/tag yet
npm version "${VERSION_INPUT}" --no-git-tag-version --allow-same-version --no-commit-hooks

NEW_VERSION=$(node -p "require('./package.json').version")
echo "New desktop release version: $NEW_VERSION"
