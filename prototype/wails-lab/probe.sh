#!/bin/sh
set -eu
cd "$(dirname "$0")"
export MACOSX_DEPLOYMENT_TARGET=13.0 CGO_CFLAGS="-mmacosx-version-min=13.0" CGO_LDFLAGS="-mmacosx-version-min=13.0"

case "${1:-}" in
isolation)
	go build -o bin/visualizer-probe ./visualizer/cmd/probe
	exec bin/visualizer-probe
	;;
*)
	echo "usage: ./probe.sh isolation" >&2
	exit 2
	;;
esac
