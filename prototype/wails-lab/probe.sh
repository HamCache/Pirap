#!/bin/sh
set -eu
cd "$(dirname "$0")"
export MACOSX_DEPLOYMENT_TARGET=13.0 CGO_CFLAGS="-mmacosx-version-min=13.0" CGO_LDFLAGS="-mmacosx-version-min=13.0"

case "${1:-}" in
isolation)
	go build -o bin/visualizer-probe ./visualizer/cmd/probe
	exec bin/visualizer-probe
	;;
stream)
	bun run build
	go build -o bin/stream ./agent/cmd/stream
	exec bin/stream
	;;
*)
	echo "usage: ./probe.sh isolation|stream" >&2
	exit 2
	;;
esac
