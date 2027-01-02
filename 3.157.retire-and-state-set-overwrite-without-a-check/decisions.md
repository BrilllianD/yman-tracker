## 2027-01-01T21:11:44Z — Bronnikov Aleksandr

phase: -
decision: retire compares the url of moved_to with the named one as exact text and refuses before any git call
why: A published tombstone cannot be taken back from clones that read it; exact text is the address rule of #155 and the refusal prints the spelling to use. Another spelling costs one rerun.
evidence: measured: prototype on 5884624; with the comparison removed both address key checks go red
result: open

## 2027-01-01T21:11:44Z — Bronnikov Aleksandr

phase: -
decision: A tombstone with another address is reported with that address, and replacing it stays a documented manual step
why: yman never forces refs/tasks/main; commits between the converted one and the tombstone may be unread and are still listed
evidence: measured: prototype; git push --force-with-lease back to the converted commit, then retire, publishes the right address
result: open

## 2027-01-02T16:32:52Z — Bronnikov Aleksandr

phase: design
decision: retire compares the server's address as exact text and never replaces a wrong tombstone on origin; it names it and the person moves the ref back
why: a wrong tombstone may be someone else's, and replacing it loses the only pointer
evidence: measured: owner's answer on 2027-01-02, all 23 points of the audit145 owner-questions note accepted
result: keep

