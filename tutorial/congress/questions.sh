#!/usr/bin/env bash
# questions.sh : the film's Congress questions, each as the door's own
# `documents` calls, run with `ceek tool` (no chat app, no model). Each call
# is printed before its answer: the same arguments, sent by a chat app's
# model through `ceek mcp`, give the same answer.
#   RECORD names the record (congress-119).
set -u
. "$(dirname "$0")/env.sh"
R=${RECORD:-congress-119}
ask() { # <what> <arguments JSON> <jq of the result>
  echo; echo "## $1"; echo "\$ ceek tool documents '$2'"
  "$CEEK" tool documents "$2" --json --corpus "$R" | jq -r "$3" || exit 1
}

echo "# What Congress says, next to what it trades"
ask "Documents by kind" \
  "{\"corpus\":\"$R\",\"group_by\":\"kind\",\"count_only\":true}" \
  '.groups[] | "\(.[1]) of kind \(.[0])"'
ask "Members whose trades are here (since 2025-01-03)" \
  "{\"corpus\":\"$R\",\"where\":{\"kind\":\"trade\"},\"group_by\":\"member_id\",\"count_only\":true}" \
  '"\(.distinct) members"'
ask "Trades read from a scanned paper form (the dataset's publisher read them; ceek did not)" \
  "{\"corpus\":\"$R\",\"where\":{\"kind\":\"trade\",\"scanned_form\":\"yes\"},\"count_only\":true}" \
  '"\(.scope.kept_by_where) trades"'

echo; echo "# A speech, next to the trades"
ask "Rep. Ro Khanna on the floor, 10 June 2025, naming five companies" \
  "{\"corpus\":\"$R\",\"where\":{\"kind\":\"speech\",\"common_name\":\"Ro Khanna\",\"date\":\"2025-06-10\"},\"text_any\":[\"Invidia\",\"Nvidia\",\"Apple\",\"Google\",\"Broadcom\",\"Tesla\"],\"passages\":true,\"limit\":1}" \
  '.rows[] | "\(.title)\n  \(.passages[0].text | gsub("\\s+"; " "))\n  \(.passages[0].cite)"'
ask "His disclosed trades in those five companies, and the days they were made" \
  "{\"corpus\":\"$R\",\"where\":{\"kind\":\"trade\",\"common_name\":\"Ro Khanna\",\"issuer\":{\"in\":[\"APPLE\",\"ALPHABET\",\"NVIDIA\",\"BROADCOM\",\"TESLA\"]}},\"group_by\":\"issuer\",\"group_values\":\"transaction_date\"}" \
  '"\(.scope.kept_by_where) trades", (.groups[] | "  \(.[0]): \(.[1]) trades on \(.[2] | length) days, \(.[2][0]) to \(.[2][-1])")'
ask "Who held them" \
  "{\"corpus\":\"$R\",\"where\":{\"kind\":\"trade\",\"common_name\":\"Ro Khanna\",\"issuer\":{\"in\":[\"APPLE\",\"ALPHABET\",\"NVIDIA\",\"BROADCOM\",\"TESLA\"]}},\"group_by\":\"owner\",\"count_only\":true}" \
  '.groups[] | "  \(.[0] | if . == "" then "(not given)" else . end): \(.[1])"'

echo; echo "# It also tells you what isn't there"
ask "Rep. Buddy Carter's floor speeches" \
  "{\"corpus\":\"$R\",\"where\":{\"kind\":\"speech\",\"common_name\":\"Buddy Carter\"},\"count_only\":true}" \
  '"\(.scope.kept_by_where) speeches"'
ask "Of those, the ones that speak of drug prices, by any of these words" \
  "{\"corpus\":\"$R\",\"where\":{\"kind\":\"speech\",\"common_name\":\"Buddy Carter\"},\"text_any\":[\"drug prices\",\"drug price\",\"drug pricing\",\"drug costs\",\"price gouging\",\"Part D\",\"negotiation\",\"Inflation Reduction Act\",\"pill penalty\",\"EPIC Act\",\"biosimilar\",\"Big Pharma\",\"drug companies\"],\"count_only\":true}" \
  '"\(.scope.kept_by_text) speeches"'
ask "The nearest: a drug word and a price word in one speech" \
  "{\"corpus\":\"$R\",\"where\":{\"kind\":\"speech\",\"common_name\":\"Buddy Carter\"},\"text_groups\":[[\"drug\",\"drugs\",\"prescription*\",\"PBM*\",\"pharmacy benefit manager*\",\"medication*\",\"medicine*\",\"insulin\",\"pharmaceutical*\",\"generic*\",\"340B\"],[\"price\",\"prices\",\"pricing\",\"cost\",\"costs\",\"afford*\",\"expensive\",\"cheaper\",\"lower\",\"savings\",\"copay*\"]],\"passages\":true}" \
  '"\(.scope.kept_by_text) speeches", (.rows[] | "  \(.title)\n    \(.passages[0].text | gsub("\\s+"; " ") | .[0:300])")'
