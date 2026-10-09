# Marked config blocks, so install is idempotent and uninstall removes exactly what it added.
# shellcheck shell=bash

BLOCK_BEGIN='-- >>> omagtd >>>'
BLOCK_END='-- <<< omagtd <<<'

# Prints FILE without the omagtd block.
without_block() {
  awk -v b="$BLOCK_BEGIN" -v e="$BLOCK_END" '$0 == b {skip = 1; next} $0 == e {skip = 0; next} !skip' "$1"
}

# Replaces (or appends) the omagtd block in FILE with CONTENT.
put_block() {
  local file=$1 content=$2 tmp
  touch "$file"
  tmp=$(mktemp)
  without_block "$file" >"$tmp"
  printf '%s\n%s\n%s\n' "$BLOCK_BEGIN" "$content" "$BLOCK_END" >>"$tmp"
  cat "$tmp" >"$file"
  rm -f "$tmp"
}

# Removes the omagtd block from FILE if present.
drop_block() {
  local file=$1 tmp
  [[ -f $file ]] || return 0
  tmp=$(mktemp)
  without_block "$file" >"$tmp"
  cat "$tmp" >"$file"
  rm -f "$tmp"
}
