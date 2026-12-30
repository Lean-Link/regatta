# Used by linux-smoke.sh and macos-smoke.sh, which set `mcp` and `cli` to the programs that were installed.

# make_plan <file>: has the MCP server make the starter plan of a house and save it, as an assistant would.
make_plan() {
  printf '%s\n' \
    '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"smoke","version":"1"}}}' \
    '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
    '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"new_plan","arguments":{"template":"construction","start":"2027-03-01"}}}' \
    '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"save_plan","arguments":{"path":"'"$1"'"}}}' |
    "$mcp" | tail -1
  [ -s "$1" ] || fail "The MCP server did not write $1"
}

# finish_is <file> <day> <what it means when it is not>
finish_is() {
  local is
  is="$("$cli" info "$1" | sed -n 's/^ *"finish": "\([0-9-]*\)T.*/\1/p')"
  echo "$(basename "$1") finishes on $is"
  [ "$is" = "$2" ] || fail "$3 (the finish in the file is ${is:-missing}, not $2)"
}
