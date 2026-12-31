# ytunes

Syncs music and podcasts to an iPod classic, looks like old iTunes, and uses about 9 MB of memory (17 MB
with 20,000 songs), plus the picture shared with the compositor: 3 MB for a window of 1100 × 720.
Written in Lean 4, with no C of its own.

![The music library, with artists and albums above the songs](screenshots/music.png)

| Podcasts | Find podcasts | iPod |
| --- | --- | --- |
| [![Followed podcasts and their episodes](screenshots/podcasts.png)](screenshots/podcasts.png) | [![All podcasts of a catalogue](screenshots/find-podcasts.png)](screenshots/find-podcasts.png) | [![Songs on the iPod and the space left](screenshots/ipod.png)](screenshots/ipod.png) |

The music in the pictures is made up.

- Music library from a folder, with an artist and album browser, search and tick boxes for what to sync.
- Podcasts from Apple, NRK and Sveriges Radio, from sources of your own, or from any feed address.
- Scrobbles to Last.fm what was played on the iPod.
- Reads and writes the iPod's database itself, signature included. A sync never
  removes songs that other programs put on the iPod.

## Building

Needs [Bazel](https://bazel.build) and a C compiler that can link statically. Lean is downloaded by
the build (660 MB, 3 GB unpacked).

    bazel run -c opt //ytunes      # build and start
    bazel test //...               # tests and proofs

The program is `bazel-bin/ytunes/bin/ytunes`, one static file with its fonts inside. Without `-c opt`,
the checks that Lean's runtime makes on itself stay in, which helps when changing the code.

## Using

Start it without arguments for the window. The same work can be done from a terminal:

    ytunes scan | sync | clock | dedup | inspect | mount | eject | refresh
    ytunes search <words or feed address>
    ytunes search-in <catalogue> <words>
    ytunes index [<catalogue>]
    ytunes subscribe <number in the last search> | unsubscribe <id> | older <id>

- FLAC, Ogg and Opus are converted with `ffmpeg`, which has to be installed for those.
- Last.fm needs an API key and secret of your own, entered in Settings.
- The iPod's clock can be set by every sync (in Settings, off at first) or with `ytunes clock`. Linux
  allows that to administrators only, so `sudo` asks for your password, in a window that needs `zenity`.
  Only `ytunes set-clock` runs as administrator: it checks that the disk is an iPod, sends it the time and ends.
- Everything is kept in `$XDG_DATA_HOME/ytunes` (usually `~/.local/share/ytunes`) as text files.
- A song that is in the music folder several times is shown once: same artist, title, album, disc and
  track, and lengths within three seconds. Lossless files are preferred, then better bitrates. No file is
  deleted; what was left out is listed in the text file `copies`.
- The iPod can have copies too, often from other programs. "Remove copies" on its page (or `ytunes dedup`)
  deletes them after asking once more. One of each stays, takes the others' places in playlists and gets
  their play counts. This is the only thing that removes other programs' songs.
- `YTUNES_IPOD=/some/folder` uses a folder as the iPod.

## How it stays small

- Lists stay in the text files' own form in memory; rows are 32-bit offsets into them.
- The picture is drawn 32 rows at a time and written to memory shared with the compositor, so the
  program never holds a whole one.
- Scans, syncs and searches run in a second process of the same program and give their memory back.
- Letters are read from the font as they are needed.
- The program restarts itself once at launch to set up its allocator (`prepare` in `Ytunes/Os/Linux.lean`).

## Podcast sources

Each catalogue is one file in `Ytunes/Sources/` that defines a `source` (see `Ytunes/Source.lean`).
Add or remove a file and build again; nothing else has to be changed. Files in
`Ytunes/Sources/Private/` work the same way, but git ignores them.

    import Ytunes.Source

    namespace Ytunes.Sources.Private.Example

    def source : Podcast.Source := {
      name := "Example"
      search := fun words => return #[{ source := "Example", title := words, author := "", feed := "https://example.com/feed" }] }

    end Ytunes.Sources.Private.Example

Only `name` and `search` are needed for shows with an ordinary RSS feed. With an `index` too, choosing
the catalogue lists its shows before anything is searched for.

## Porting

| To support | Write | Name it in |
| --- | --- | --- |
| another operating system | a value of `Os` (`Ytunes/Os.lean`), like `Ytunes/Os/Linux.lean` | `Ytunes/Platform.lean` |
| another windowing system | a function returning a `Window` (`Ytunes/Window.lean`), like `Ytunes/Window/Wayland.lean` | `Ytunes/Window/Platform.lean` |

The types in `Os` make each port prove that it stays inside the buffers it is given. Files that Unix
systems have in common are read outside it: `/etc/resolv.conf`, `/etc/hosts`, `/etc/localtime` and
the list of trusted certificates (`Ytunes/Http.lean`, `Ytunes/Sys.lean`).

So far there is x86-64 Linux with Wayland.

## What is proved

`bazel test //ytunes:proofs` replays every declaration through Lean's kernel and fails if one rests
on `sorry` or on more than Lean's own axioms. The theorems say:

- Sending and receiving never touch memory outside the buffer (`Os.lean`, `Os/Linux.lean`).
- Structures passed to the kernel have the size it expects, and a file passed to another program is the one meant.
- Loops over tables and pixels stay inside their arrays, so the compiled code has no checks in them
  (`Scan.lean`, `Draw.lean`). Looking for a byte finds the first one there is.
- A table always ends with the end of a line, so reading a field cannot run off the end of the file,
  and it never gets into the next line. That is why nothing looks for the end while reading.
- Records read from the iPod's database lie inside the file, however damaged it is.
- A sync never removes another program's songs, and arranging tracks neither loses nor repeats any.
- A song is only left out of the library, or removed from the iPod, as a copy if an equal one stays, and
  no two that stay are equal.
- Messages to the compositor state their true length, and no strip of the picture lies outside shared memory.

Not proved, but trusted: that the declarations of system calls and OpenSSL functions match their
manuals, `Ytunes/Memory.lean`, Lean, the Linux kernel and OpenSSL. That the iPod accepts the
database, and that the window looks right, is tested, not proved.

## Limits

- No cover art, and no gapless playback data for new songs.
- Songs bought with Apple's copy protection are skipped.
- NRK series that can only be streamed are left out.
