# Lilex Nerd Font Mono (test subset)

A glyph-subset of `LilexNerdFontMono-Regular.ttf` for the cell-layout tests:
Latin + punctuation, box-drawing, Nerd Font icons, combining marks, and the
`..`/`...` ligature (GSUB + GPOS kept). ~87 KB vs the full 2.5 MB.

Source: <https://github.com/ryanoasis/nerd-fonts> patching
<https://github.com/mishamyrt/Lilex>. Licensed under the SIL Open Font
License 1.1 — see `LICENSE.txt`.

Regenerate with fontTools:

```bash
pyftsubset LilexNerdFontMono-Regular.ttf \
  --text-file=<glyph list> --layout-features='*' \
  --output-file=LilexNerdFontMono-Regular-subset.ttf
```
