#!/usr/bin/env bash
# fetch.sh [--since YYYY-MM-DD] : llama.cpp's public record from GitHub's
# GraphQL API, kept as the pages GitHub answered, in
# $CEEK_TUTORIAL/llama/source/github:
#   issues-NNNNN.json   50 issues a page, open and closed, each with its comments
#   changes-NNNNN.json  50 merged pull requests a page, each with the issues
#                       GitHub records it closing and the files it changed
# Without --since it is the whole record, oldest first: about 430 requests
# by the shipped github-repository recipe's count, and more for the long
# threads (on 30 November 2026 the closed issues, their comments and the
# merged pull requests were 72,134 documents). --since keeps what was opened
# on or after that day, newest first: the week from 14 December 2026 was 9
# requests and 25 seconds.
#
# GitHub's GraphQL API answers only with a token, any token that can read
# public repositories: set GH_TOKEN (or GITHUB_TOKEN), as in
#   GH_TOKEN=$(gh auth token) tutorial/llama/fetch.sh --since 2026-12-01
# It is sent to api.github.com and nowhere else, and never printed or kept.
#
# A stopped fetch goes on from its last whole page when run again. A finished
# one is the record as of that day; fetch.sh does not bring it up to date
# (a pull request opened before the last page and merged after it would be
# missed), so for a newer one remove the folder and fetch again.
# Needs curl and jq. The record is public; issue and comment text belongs to
# its authors under GitHub's terms, so it is kept on your computer and never
# republished.
set -u
. "$(dirname "$0")/env.sh"
OWNER=ggml-org
REPO=llama.cpp
since=""
while [ $# -gt 0 ]; do
  case $1 in
    --since) since=${2:?--since YYYY-MM-DD}; shift 2 ;;
    *) echo "usage: fetch.sh [--since YYYY-MM-DD]" >&2; exit 2 ;;
  esac
done
case $since in
  ''|[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]) ;;
  *) echo "--since takes a day as YYYY-MM-DD, not '$since'" >&2; exit 2 ;;
esac
for t in curl jq; do command -v $t >/dev/null || { echo "needs $t" >&2; exit 2; }; done
token=${GH_TOKEN:-${GITHUB_TOKEN:-}}
[ -n "$token" ] || {
  echo "no token: GitHub's GraphQL API answers only with one. Set GH_TOKEN (or GITHUB_TOKEN) to a token" >&2
  echo "that can read public repositories, for example: GH_TOKEN=\$(gh auth token) $0 --since 2026-12-01" >&2
  exit 2
}
G=$SRC/github
mkdir -p "$G"
# One folder holds one fetch: pages of a --since fetch and of a whole one, or
# of two days, are not the same record.
want="$OWNER/$REPO since=${since:-the beginning}"
if [ -s "$G/fetch.txt" ]; then
  have=$(cat "$G/fetch.txt")
  [ "$have" = "$want" ] || {
    echo "$G holds another fetch ($have), and this one is $want." >&2
    echo "Remove that folder to start this one, or run fetch.sh as that one was run." >&2
    exit 2
  }
else
  echo "$want" > "$G/fetch.txt"
fi
# Oldest first for the whole record, so a page's place does not move as new
# issues are opened; newest first with --since, so the walk can stop at it.
dir=ASC; [ -n "$since" ] && dir=DESC

ISSUE_FIELDS='number title body url state createdAt closedAt author { login } labels(first: 20) { nodes { name } }'
COMMENTS='pageInfo { hasNextPage endCursor } nodes { id url body createdAt author { login } }'
CHANGE_FIELDS='number title body url createdAt mergedAt baseRefName author { login } mergeCommit { oid } closingIssuesReferences(first: 25) { nodes { number } }'
FILES='pageInfo { hasNextPage endCursor } nodes { path }'
HEAD='query($owner: String!, $repo: String!, $after: String, $dir: OrderDirection!) { rateLimit { remaining resetAt } repository(owner: $owner, name: $repo)'
Q_ISSUES="$HEAD { issues(first: 50, after: \$after, orderBy: {field: CREATED_AT, direction: \$dir}) { pageInfo { hasNextPage endCursor } nodes { $ISSUE_FIELDS comments(first: 100) { $COMMENTS } } } } }"
Q_CHANGES="$HEAD { pullRequests(states: MERGED, first: 50, after: \$after, orderBy: {field: CREATED_AT, direction: \$dir}) { pageInfo { hasNextPage endCursor } nodes { $CHANGE_FIELDS files(first: 100) { $FILES } } } } }"
ONE='query($owner: String!, $repo: String!, $n: Int!, $after: String) { rateLimit { remaining resetAt } repository(owner: $owner, name: $repo)'
Q_COMMENTS="$ONE { issue(number: \$n) { comments(first: 100, after: \$after) { $COMMENTS } } } }"
Q_FILES="$ONE { pullRequest(number: \$n) { files(first: 100, after: \$after) { $FILES } } } }"

# gql <query> <variables JSON> <file> : one request, its answer in <file>.
# The token goes to curl on its standard input, so it is in no command line.
# A gateway error or an answer GitHub cut short is asked again, three times.
gql() {
  local try=0 code
  jq -cn --arg q "$1" --argjson v "$2" '{query: $q, variables: $v}' > "$G/.request.json"
  while :; do
    try=$((try + 1))
    code=$(printf 'header = "Authorization: Bearer %s"\n' "$token" | curl -sS -K - -o "$3" -w '%{http_code}' \
      -A ceek-tutorial -H 'Content-Type: application/json' --max-time 180 \
      --data-binary "@$G/.request.json" https://api.github.com/graphql) || code=000
    if [ "$code" = 200 ] && jq -e '(.errors | not) and .data.repository != null' "$3" >/dev/null 2>&1; then
      left=$(jq -r '.data.rateLimit.remaining // 5000' "$3")
      sleep 1
      return 0
    fi
    case $code in
      401) echo "GitHub refused the token (HTTP 401)" >&2; return 1 ;;
      403|429) echo "GitHub's rate limit (HTTP $code): $(jq -r '.message // empty' "$3" 2>/dev/null). Run fetch.sh again later; it goes on from here." >&2; return 1 ;;
    esac
    [ $try -lt 3 ] || {
      echo "GitHub did not answer a request after 3 tries (HTTP $code): $(jq -c '.errors // .message // empty' "$3" 2>/dev/null | cut -c1-300)" >&2
      echo "Run fetch.sh again; it goes on from the last whole page." >&2
      return 1
    }
    sleep 10
  done
}

# rest <page> <connection> <one> <list> <query> : a list longer than its first
# hundred (an issue's comments, a pull request's files), asked for to its end
# and joined to the record on the page.
rest() {
  local page=$1 conn=$2 one=$3 list=$4 num cur
  jq -r --arg c "$conn" --arg l "$list" \
    '.data.repository[$c].nodes[] | select(.[$l].pageInfo.hasNextPage) | "\(.number) \(.[$l].pageInfo.endCursor)"' "$page" > "$G/.rest.txt"
  while read -r num cur <&3; do
    while [ -n "$cur" ]; do
      gql "$5" "$(jq -cn --arg o "$OWNER" --arg r "$REPO" --argjson n "$num" --arg a "$cur" '{owner: $o, repo: $r, n: $n, after: $a}')" "$G/.more.json" || return 1
      jq --slurpfile more "$G/.more.json" --argjson n "$num" --arg c "$conn" --arg one "$one" --arg l "$list" '
        $more[0].data.repository[$one][$l] as $m
        | (.data.repository[$c].nodes[] | select(.number == $n) | .[$l]) |= (.nodes += $m.nodes | .pageInfo = $m.pageInfo)' \
        "$page" > "$page.joined" && mv "$page.joined" "$page" || return 1
      cur=$(jq -r --arg one "$one" --arg l "$list" '.data.repository[$one][$l].pageInfo | if .hasNextPage then .endCursor else "" end' "$G/.more.json")
    done
  done 3< "$G/.rest.txt"
}

# walk <name> <connection> <one> <list> <query> <list's query> : every page of
# one connection. Where it stands is the last whole page's own cursor.
walk() {
  local name=$1 conn=$2 n last after page more older
  [ -e "$G/$name.done" ] && { echo "have  $name: all pages"; return 0; }
  n=$(ls "$G" | grep -c "^$name-[0-9]*\.json$")
  after=null
  if [ "$n" -gt 0 ]; then
    last=$G/$name-$(printf %05d "$n").json
    if [ "$(jq -r --arg c "$conn" '.data.repository[$c].pageInfo.hasNextPage' "$last")" != true ]; then
      : > "$G/$name.done"; echo "have  $name: all pages"; return 0
    fi
    after=$(jq --arg c "$conn" '.data.repository[$c].pageInfo.endCursor' "$last")
    echo "going on with $name from page $((n + 1))"
  fi
  while :; do
    n=$((n + 1)); page=$G/$name-$(printf %05d "$n").json
    gql "$5" "$(jq -cn --arg o "$OWNER" --arg r "$REPO" --argjson a "$after" --arg d "$dir" '{owner: $o, repo: $r, after: $a, dir: $d}')" "$page.part" || return 1
    rest "$page.part" "$conn" "$3" "$4" "$6" || return 1
    more=$(jq -r --arg c "$conn" '.data.repository[$c].pageInfo.hasNextPage' "$page.part")
    after=$(jq --arg c "$conn" '.data.repository[$c].pageInfo.endCursor' "$page.part")
    older=false
    if [ -n "$since" ]; then
      older=$(jq -r --arg c "$conn" --arg s "$since" 'any(.data.repository[$c].nodes[]; .createdAt < $s)' "$page.part")
      jq --arg c "$conn" --arg s "$since" '.data.repository[$c].nodes |= map(select(.createdAt >= $s))' "$page.part" > "$page.kept" \
        && mv "$page.kept" "$page.part" || return 1
    fi
    mv "$page.part" "$page"
    printf '\r%s: page %s (%s requests left this hour) ' "$name" "$n" "$left" >&2
    if [ "$more" != true ] || [ "$older" = true ]; then : > "$G/$name.done"; break; fi
    [ "$left" -gt 50 ] || {
      echo >&2; echo "GitHub's hourly allowance is nearly used. Run fetch.sh again after $(jq -r '.data.rateLimit.resetAt' "$page"); it goes on from here." >&2
      return 1
    }
  done
  echo >&2
}

left="?"
walk issues issues issue comments "$Q_ISSUES" "$Q_COMMENTS" || exit 1
walk changes pullRequests pullRequest files "$Q_CHANGES" "$Q_FILES" || exit 1
rm -f "$G/.request.json" "$G/.more.json" "$G/.rest.txt"

# What the pages hold, counted here from GitHub's own fields, apart from
# ceek: install.sh's graph should hold the same.
count() { jq "$2" "$G"/$1-*.json | awk '{s += $1} END {print s + 0}'; }
echo "issues: $(count issues '.data.repository.issues.nodes | length'), their comments: $(count issues '[.data.repository.issues.nodes[].comments.nodes[]] | length')"
echo "merged pull requests: $(count changes '.data.repository.pullRequests.nodes | length'), the issues they close: $(count changes '[.data.repository.pullRequests.nodes[].closingIssuesReferences.nodes[]] | length') links, the files they changed: $(count changes '[.data.repository.pullRequests.nodes[].files.nodes[]] | length') links"
echo "in $G ($(du -sh "$G" | cut -f1)), $want"
echo "next: $(dirname "$0")/code.sh"
