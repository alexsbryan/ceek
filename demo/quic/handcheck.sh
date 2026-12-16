#!/bin/bash
# handcheck.sh : no-model checks that the door finds facts the desk keys
# rest on, one per kind of material: a chat line, a minutes line, a mail
# body that is base64 in the archive, a mail fact in a long thread.
#   env DOOR (http://127.0.0.1:28902/mcp)
set -u
export DOOR=${DOOR:-http://127.0.0.1:28902/mcp}
C=$HOME/dev/cec-hitl/gather/call.sh
q() { # <label> <args json>
  echo "== $1"
  bash "$C" documents "$2" | jq -r '.result.structuredContent // (.result.content[0].text | fromjson? // .)' \
    | jq -r '"\(.scope.kept_by_text // .scope.count // "?") matched; " + ([(.rows // [])[:5][] | ((.fields.sent // .fields.date // "") + " " + (.fields.from // .title // "") + " | " + (.fields.subject // "") + " " + ((.passages[0].text // "")[:120] | gsub("\\s+"; " ")))] | join("\n   "))' 2>/dev/null
}
# Q3: IETF 114 chat, reordering threshold call (chat author Jana Iyengar)
q "chat: reordering at IETF 114" '{"corpus":"quic-notes","text_all":["reorder*"],"where":{"meeting":"114"},"show":["date","title","kind"]}'
# Q24: Lars Eggert 23 Sep 2016 implementation feedback mentioning byte order (base64 body)
q "mail: byte order before Oct 2016" '{"corpus":"quic-mail","text_any":["endian*","byte order*"],"where":{"sent":{"lt":"2016-10-15"}},"show":["sent","from","subject"],"sort_by":"sent"}'
# Q14: Jared Mauch 27 May 2020, memcached / reflector ports
q "mail: memcached before 2021" '{"corpus":"quic-mail","text_any":["memcached","11211"],"where":{"sent":{"lt":"2021-01-01"}},"show":["sent","from","subject"],"sort_by":"sent"}'
# Q18: Melbourne interim minutes, design team for connection IDs
q "minutes: design team, Melbourne interim" '{"corpus":"quic-notes","text_all":["design team"],"where":{"kind":"minutes","date":{"lt":"2018-03-01"}},"show":["date","title"]}'
# Aliases: ekr in chat vs mail
q "mail: from Eric Rescorla count" '{"corpus":"quic-mail","text_any":["ekr"],"count_only":true}'
