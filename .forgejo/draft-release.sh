#!/usr/bin/env bash
# Adds files to the draft release of the tag that is being built, and makes the
# draft if there is none.
set -euo pipefail

api="$SERVER/api/v1/repos/$GITHUB_REPOSITORY/releases"
ask() { curl -fsS -H "Authorization: token $TOKEN" "$@"; }

id=$(ask "$api?draft=true&limit=50" | jq --arg tag "$GITHUB_REF_NAME" '[.[] | select(.tag_name == $tag)][0].id // empty')
if [ -z "$id" ]; then
	id=$(jq -n --arg tag "$GITHUB_REF_NAME" '{tag_name: $tag, name: "Rook IDE \($tag | ltrimstr("v"))", draft: true}' |
		ask -H 'Content-Type: application/json' -d @- "$api" | jq .id)
fi
for file in "$@"; do
	ask -F "attachment=@$file" "$api/$id/assets?name=$(basename "$file")" | jq -r '"\(.name) \(.size)"'
done
