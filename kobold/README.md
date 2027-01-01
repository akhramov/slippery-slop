# kobold

Converts MOBI, AZW, AZW3 and PRC books and PDFs to KEPUB, the format that Kobo's readers handle best, on the reader
itself: a page in its browser lists the books with their covers and a button to convert each.
Written in Lean 4, with no C of its own.

- Reads the old Mobipocket format and the newer KF8, with pictures, fonts, links and contents.
- Makes running text of PDFs: words, paragraphs, headings, quotes, notes and contents, without the headers and
  page numbers. Formulas and tables come out jumbled, only JPEG pictures are kept, and scanned pages need to have
  text behind them. **Convert all** leaves PDFs out, as some are best as they are.
- Never deletes or changes an original, and never replaces a book that it did not make. An original can be
  put away, so that the book is not listed twice, and taken back.
- Refuses books with copy protection, and those that are cut short.
- Only the reader itself can open the page.

## Building

    bazel test //kobold/...              # tests and proofs
    bazel build -c opt //kobold          # for this computer
    bazel build -c opt //kobold:kobo     # for a Kobo

Lean is not released for the 32-bit ARM processors in these readers, so the last one also compiles Lean's own
library and runtime from source, which takes a few minutes the first time.

## Installing

Needs [NickelMenu](https://pgaskin.net/NickelMenu/) on the reader. With the reader connected and mounted:

    bazel run -c opt //kobold:install

The folder of the reader can be given after `--`, if it is not found by itself.

Then there are two buttons in its menu: **Convert books**, which opens the page, and **Add converted books**,
which makes the reader look for new ones. What happened the last time is in `.adds/kobold/log`.

## From a terminal

    kobold convert <book.mobi> [<book.kepub.epub>]
    kobold list <folder>
    kobold all <folder>
    kobold serve <folder>
