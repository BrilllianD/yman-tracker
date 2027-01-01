# Sync files a comment or a decision under the wrong task when several tasks have identical m.yml files

Found while designing the fix of #150, not part of the audit itself. Reproduced in throwaway clones, before and after that fix.

Tasks created in the same second with the same fields have byte-identical `m.yml` files. When one clone retitles several of them and another clone writes their first comment or decision, git's rename detection pairs the old and new folders by content, and pairs them wrongly. `merge.directoryRenames=true` then places the new `d.md` or `decisions.md` in the folder of another task. The sync exits 0 and prints no warning.

Plans that add several tasks at once (`add --sections`) make identical files likely. With different tags the files differ and the problem does not appear.

- Where: `merge_remote` and `finish_clean_merge` in src/commands/sync.rs
- Done when:
  - a test adds three tasks in one second with equal fields, retitles all three on A, writes the first comment and the first decision of each on B, syncs B and then A, and every entry is in its own task on both clones.
  - if the pairing cannot be made right in every case, a merge that moved an entry to another task id is refused or reported, never silent.
