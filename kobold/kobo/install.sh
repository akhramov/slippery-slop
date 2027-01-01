#!/bin/sh
# Puts kobold on a Kobo that is connected and mounted: install.sh <package> [<folder of the reader>]
set -eu
package=$1
reader=${2:-$(findmnt --noheadings --first-only --output TARGET --source LABEL=KOBOeReader || true)}
if [ ! -d "$reader/.kobo" ]; then
	echo "There is no Kobo at '$reader'. Connect it, tap Connect on it, and open it in the file manager." >&2
	exit 1
fi
tar --extract --file "$package" --no-same-owner --directory "$reader"
sync
echo "kobold is on the reader at $reader. Eject it before unplugging."
