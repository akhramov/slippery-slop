#!/bin/sh
# Starts the catalogue on the reader, and leaves a log next to this file.
export PATH=/sbin:/usr/sbin:/bin:/usr/bin
export KOBOLD_LOG=/mnt/onboard/.adds/kobold/log
cd /mnt/onboard/.adds/kobold || exit 1
: >log
{
	date
	uname -a
	ifconfig lo 127.0.0.1 up
	# It runs from a copy, so that the disk can be connected to a computer meanwhile.
	if ! cmp -s kobold /tmp/kobold-start; then
		killall kobold
		cp kobold /tmp/kobold-start && chmod 755 /tmp/kobold-start
	fi
	/tmp/kobold-start start
	result=$?
	# Whether the page can be had at all, apart from the browser.
	wget -T 3 -O /dev/null http://127.0.0.1:8437/
	echo "wget: $?"
} >>log 2>&1
exit $result
