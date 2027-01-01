## 2027-01-01T19:35:18Z — claude-code

From the design of #150 (plan s3, Risks): with one short comment in the base, A closes the task with a long comment while B comments. B's sync stops with exit 3 on d.md ('no conflict markers'), before and after the #150 fix. After the printed --ours advice, --continue stops again with 'task 1 is split ... keep one copy of each', so keeping one copy drops the other side's comments. Plain git merges this case cleanly with -X find-renames=20%, and does not from 30% up. Cover it together with the advice texts.

