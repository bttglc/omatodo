# Marked config blocks, so install is idempotent and uninstall removes exactly what it added.
# shellcheck shell=bash

BLOCK_BEGIN='-- >>> omatodo >>>'
BLOCK_END='-- <<< omatodo <<<'

# Prints FILE without the omatodo block (only strips blocks that have a matching end marker).
without_block() {
  awk -v b="$BLOCK_BEGIN" -v e="$BLOCK_END" '
    { line[NR] = $0 }
    END {
      for (i = 1; i <= NR; i++) {
        if (line[i] == b) {
          j = i + 1
          while (j <= NR && line[j] != e) j++
          if (j <= NR) { i = j; continue }
        }
        print line[i]
      }
    }' "$1"
}

# Replaces (or appends) the omatodo block in FILE with CONTENT.
put_block() {
  local file=$1 content=$2 tmp
  touch "$file"
  tmp=$(mktemp)
  trap 'rm -f "${tmp:-}"' RETURN
  without_block "$file" >"$tmp"
  printf '%s\n%s\n%s\n' "$BLOCK_BEGIN" "$content" "$BLOCK_END" >>"$tmp"
  cat "$tmp" >"$file"
}

# Removes the omatodo block from FILE if present.
drop_block() {
  local file=$1 tmp
  [[ -f $file ]] || return 0
  tmp=$(mktemp)
  trap 'rm -f "${tmp:-}"' RETURN
  without_block "$file" >"$tmp"
  cat "$tmp" >"$file"
}

# JSONC files (the Omarchy menu): the block goes right after the file's first `{`. Omarchy only
# strips comments that fill a whole line, so every marker is a line of its own; when text followed
# the `{` on its line, the "joined" begin marker says so, and removing the block joins it back.
JSONC_BEGIN='// >>> omatodo >>>'
JSONC_BEGIN_JOINED='// >>> omatodo >>> (joined)'
JSONC_END='// <<< omatodo <<<'

# Prints FILE without the omatodo JSONC block, exactly as it was before the block went in.
without_jsonc_block() {
  awk -v b="$JSONC_BEGIN" -v bj="$JSONC_BEGIN_JOINED" -v e="$JSONC_END" '
    { line[NR] = $0 }
    END {
      n = 0
      for (i = 1; i <= NR; i++) {
        if (line[i] == b || line[i] == bj) {
          joined = (line[i] == bj)
          j = i + 1
          while (j <= NR && line[j] != e) j++
          if (j <= NR) {
            i = j
            if (joined && i < NR && n > 0) { i++; out[n] = out[n] line[i] }
            continue
          }
        }
        out[++n] = line[i]
      }
      for (k = 1; k <= n; k++) print out[k]
    }' "$1"
}

# Replaces (or adds) the omatodo block in the JSONC FILE with CONTENT (entries ending in commas).
put_jsonc_block() {
  local file=$1 content=$2 tmp tmp2
  tmp=$(mktemp)
  tmp2=$(mktemp)
  trap 'rm -f "${tmp:-}" "${tmp2:-}"' RETURN
  if [[ -s $file ]] && grep -q '{' "$file"; then
    without_jsonc_block "$file" >"$tmp"
  else
    printf '{\n}\n' >"$tmp"
  fi
  CONTENT=$content awk -v b="$JSONC_BEGIN" -v bj="$JSONC_BEGIN_JOINED" -v e="$JSONC_END" '
    !done && $0 !~ /^[[:space:]]*\/\// && (i = index($0, "{")) {
      rest = substr($0, i + 1)
      print substr($0, 1, i)
      print (rest == "" ? b : bj)
      print ENVIRON["CONTENT"]
      print e
      if (rest != "") print rest
      done = 1
      next
    }
    { print }' "$tmp" >"$tmp2"
  cat "$tmp2" >"$file"
}

# Removes the omatodo block from the JSONC FILE if present.
drop_jsonc_block() {
  local file=$1 tmp
  [[ -f $file ]] || return 0
  tmp=$(mktemp)
  trap 'rm -f "${tmp:-}"' RETURN
  without_jsonc_block "$file" >"$tmp"
  cat "$tmp" >"$file"
}

# Takes widget ID off every section of the Omarchy bar in FILE (shell.json), for when the shell
# can't be asked to (outside the graphical session). Leaves the file alone when ID isn't there.
drop_bar_widget() {
  local file=$1 id=$2 tmp
  [[ -f $file ]] && command -v jq >/dev/null || return 0
  jq -e --arg id "$id" '[.bar.layout? // {} | .[]? | arrays | .[] | .id?] | index($id) != null' "$file" >/dev/null 2>&1 || return 0
  tmp=$(mktemp)
  trap 'rm -f "${tmp:-}"' RETURN
  if jq --arg id "$id" '.bar.layout |= with_entries(.value |= if type == "array" then map(select(.id? != $id)) else . end)' \
    "$file" >"$tmp"; then
    cat "$tmp" >"$file"
  fi
}
