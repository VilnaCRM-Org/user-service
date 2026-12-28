#!/bin/sh
# One read-only request against a deployed service, for checks that may run against prod.
#
# Usage: deploy/verify/readonly.sh GET|HEAD URL [EXPECTED_STATUS]
#
# Any other method is refused before anything is sent. Redirects are not followed, and ~/.curlrc is
# not read, so no setting of the caller can add a body or a header.
# Exit status: 0 the expected status (default 200); 1 another answer or none; 2 refused.
set -eu

refuse() {
  echo "readonly: $*" >&2
  exit 2
}
[ $# -ge 2 ] && [ $# -le 3 ] || refuse "usage: deploy/verify/readonly.sh GET|HEAD URL [EXPECTED_STATUS]"
method=$1
url=$2
want=${3:-200}
case $method in
  GET) head= ;;
  HEAD) head=--head ;;
  *) refuse "$method is not read-only; only GET and HEAD are sent" ;;
esac
case $url in
  http://* | https://*) ;;
  *) refuse "not an http(s) URL: $url" ;;
esac

got=$(curl -q --silent --show-error --globoff --max-time 10 ${head:+"$head"} \
  --output /dev/null --write-out '%{http_code}' --url "$url") || got=none
if [ "$got" != "$want" ]; then
  echo "readonly: $method $url answered $got, expected $want" >&2
  exit 1
fi
echo "readonly: $method $url answered $got"
