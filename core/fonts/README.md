# Fonts of the exported documents

The PDF, Word and HTML reports use these fonts, and embed them (PDF and HTML:
the characters a document uses; Word: the whole fonts, so that the document
stays editable). The build compresses them into the library (`build.rs`), so
that every build carries the fonts it needs.

| File | Font |
|---|---|
| `LiberationSans-Regular.ttf` | Liberation Sans Regular 2.1.5 |
| `LiberationSans-Bold.ttf` | Liberation Sans Bold 2.1.5 |
| `LiberationMono-Regular.ttf` | Liberation Mono Regular 2.1.5 |

Copyright (c) 2010 Google Corporation, with Reserved Font Arimo, Tinos and
Cousine; copyright (c) 2012 Red Hat, Inc., with Reserved Font Name
Liberation. Licensed under the SIL Open Font License, version 1.1 (`LICENSE`).
The files are unmodified copies of the Liberation 2.1.5 release.
