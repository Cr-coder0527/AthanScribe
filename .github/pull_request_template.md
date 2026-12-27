## Summary

<!-- What does this pull request change, and why? Link related issues. -->

## Checklist

- [ ] `cargo check --workspace` passes with no new warnings or errors
- [ ] `cargo test -p athanscribe-core` passes
- [ ] `npm run build` passes (`tsc` + `vite build`)
- [ ] No `unwrap()`, `expect()` or `panic!` added to library code
- [ ] `raw_text` is never overwritten (edits go to `edited_text` only)
- [ ] Canonical Myanmar Unicode is stored; Zawgyi remains a display/export toggle
- [ ] No model weights (`.gguf`, `.onnx`, `.bin`) committed to Git
- [ ] Model catalog changes verify upstream URL/size/SHA-256 and license (CER noted if recommending a model)
- [ ] Docs/Templates updated when behavior or setup changes

## Notes for reviewers

<!-- Screenshots, trade-offs, follow-ups, or OS-specific caveats. -->
