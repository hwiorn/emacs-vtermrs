#!/bin/bash
# Test script to verify scrollback rendering optimization
# This generates 3500 lines to exceed vtermrs--sb-max-buffer-lines (3000)

echo "Generating 3500 lines to test scrollback rendering..."
echo "Watch for screen flicker when pressing Enter after this completes."
echo ""

for i in {1..3500}; do
    echo "Line $i: This is test output to fill the scrollback buffer and trigger virtual scrollback trimming"
done

echo ""
echo "=== TEST COMPLETE ==="
echo "Now press Enter a few times and watch for flicker."
echo "EXPECTED: Only cursor line should update (no flicker)"
echo "OLD BEHAVIOR: Entire screen would redraw (visible flicker)"
