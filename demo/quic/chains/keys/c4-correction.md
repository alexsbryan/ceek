For the record: Rob Wilton didn't drop his DISCUSS on the invariants draft because nothing needed fixing. Martin Thomson agreed the problem was overreach in the transport draft and opened PR 4471 there, to remove the SHOULD about setting the QUIC bit in Version Negotiation packets. Wilton cleared the invariants DISCUSS on the understanding that the fix would land in transport.

## Rests on

- mail 2021-01 "Re: Robert Wilton's Discuss on draft-ietf-quic-invariants-12: (with DISCUSS)" Martin Thomson, Tue 05 Jan 2021 10:40:16 +1100, <fde6d8ff-44de-4300-8b63-aee690b7458c@www.fastmail.com>: "This is a little bit of overreach in the transport draft. I agree that removing the recommendation is sensible. I've opened https://github.com/quicwg/base-drafts/pull/4471 for this."
- mail 2021-01 "Robert Wilton's No Objection on draft-ietf-quic-invariants-12: (with COMMENT)" Robert Wilton via Datatracker, Wed 06 Jan 2021 09:47:20 -0800, <160995524090.4137.5712715106403169716@ietfa.amsl.com>: "Martin has indicated that my discuss issue will be resolved as an update to the quic transport draft (https://github.com/quicwg/base-drafts/pull/4471), hence clearing the discuss on the invariants draft ..."
- mail 2021-01 "Weekly github digest (QUIC Activity Summary)" Sun 17 Jan 2021, <20210117081306.AD23024005D@mailuser.nyi.internal>: "#4471 Remove SHOULD regarding QUIC bit on VN (1 by martinthomson) ... [-transport] [design]"
- Contrast (why it is thin): mail 2021-01 "Resolution of design issues identified during IESG Review" Lars Eggert, Wed 13 Jan 2021, <C3E1321A-D279-4C48-994A-44D7365EADF8@eggert.org>, lists "Robert Wilton Invariants Discuss 1 - #4468 ... The proposed resolution is to close with no action". PR 4471 appears in that mail only as the resolution of "Éric Vyncke's Transport Comment 13 - #4536". Vyncke's comment raised the same point: "I find a little weird that the 'unused' field have a SHOULD setting for the MSB" (mail 2021-01 "Re: Éric Vyncke's No Objection on draft-ietf-quic-transport-33" Lucas Pardue, Wed 6 Jan 2021 04:00:23 +0000, <CALGR9obsCX9t9WV=Z0MxT072nB2vpGp4G+gjJCkf-QQ=A5NUYw@mail.gmail.com>).

## Effort

- `grep -n '4471' 2020-1*.mail 2021-0[1-3].mail`: the hits are MT's 5 Jan mail, a quote of it, Wilton's No Objection comment, the 13 Jan chairs' list (as the resolution of #4536), the 17 Jan digest, and Magnus Westerlund's 2 Feb quote of the chairs' list. No other mail names it.
- `grep -n "issues/4468\|#4468"`: Lucas's issue mapping, the 13 Jan list ("close with no action") and the 17 Jan digest (closed that week, labels [-invariants] [-transport] [design] [iesg]).
- Read Wilton's invariants DISCUSS (4 Jan): it asks whether the fixed bit SHOULD be set and suggests removing the SHOULD from transport. Read Vyncke's comment for Section 17.2.1 (the same point) in Lucas's mapping mail, with #4536 beside it.
- Checked that the correction is not guessable from C4-3's wording: C4-3 does not mention invariants, Version Negotiation or Wilton.
