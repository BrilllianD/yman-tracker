## 2027-01-01T19:37:07Z — claude-code

slice S2a: refresh respects the clone lock (part 1 of 3)

## 2027-01-01T19:45:55Z — claude-code

2a4be9b, merged in cda3450: slice S2a, readers and refresh leave refs/yman/local alone while a writer holds the lock (first Done-when line). Open: input before the lock (S2b), undo of own paths only (S2c).

