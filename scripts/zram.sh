#!/bin/sh
set -eu

if grep -q '^/dev/zram0 ' /proc/swaps; then
  exit 0
fi
modprobe zram
echo 1 > /sys/block/zram0/reset
echo zstd > /sys/block/zram0/comp_algorithm
echo 4G > /sys/block/zram0/disksize
mkswap /dev/zram0 > /dev/null
swapon --priority 100 /dev/zram0
sysctl -q vm.swappiness=100
