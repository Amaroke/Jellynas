#!/bin/sh
start=$(date +%s)
while [ $(($(date +%s) - start)) -lt 300 ]; do
  curl --fail --silent --output /dev/null --max-time 5 http://flaresolverr:8191/health && exit 0
  if [ $? -eq 6 ] && [ $(($(date +%s) - start)) -ge 30 ]; then
    echo "FlareSolverr is not running, starting Prowlarr without it"
    exit 0
  fi
  sleep 5
done
echo "FlareSolverr is still not healthy after 5 minutes, starting Prowlarr anyway"
