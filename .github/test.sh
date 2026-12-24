#!/usr/bin/env bash
# All the tests, on a shared and slow runner: a test that measures time or shares the theme can
# fail beside a thousand others and pass alone. One that failed is run again on its own, and both
# results are kept (test-results/, and the run's summary): failed alone too, it fails the build;
# passed, it is marked flaky.
set -uo pipefail
to=test-results
sum=${GITHUB_STEP_SUMMARY:-$to/summary.md}
mkdir -p "$to"
if cargo test --release --locked 2>&1 | tee "$to/all.log"; then exit 0; fi
failed=$(tr -d '\r' < "$to/all.log" | grep -E '^test .* \.\.\. FAILED$' | sed -E 's/^test (.*) \.\.\. FAILED$/\1/')
# (it did not build, or ended in the middle)
[ -n "$failed" ] || exit 1
printf '| Test | With the others | On its own |\n| --- | --- | --- |\n' >> "$sum"
code=0
for t in $failed; do
  log="$to/alone-${t//:/-}.log"
  # (a name that finds no test passes too: one has to have run)
  if cargo test --release --locked -- --exact "$t" --test-threads=1 2>&1 | tee "$log" && grep -q 'ok\. 1 passed' "$log"; then
    echo "| \`$t\` | failed | passed: **flaky** |" >> "$sum"
    echo "::warning title=Flaky test::$t failed with the others and passed on its own"
  else
    echo "| \`$t\` | failed | failed |" >> "$sum"
    echo "::error title=Failed test::$t failed with the others and on its own"
    code=1
  fi
done
exit $code
